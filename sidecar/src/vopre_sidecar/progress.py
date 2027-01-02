"""進度回報：流程只送「進度 + 階段代碼」，顯示文字（含輪播的趣味文案）由前端負責。

progress 是 callable(fraction, stage, step_fraction) 或 None：
- fraction：整個工作的進度（0~1）。
- step_fraction：這個階段自己的進度（0~1）；None 表示這個階段量不出進度。

階段代碼依序為：
probe_source, prepare_audio, sep_vocals, sep_karaoke, duet（有開對唱分離時）, dereverb, beat_grid,
analyze_key, pad_stems, main_midi, backing_midi, video（有要保留影片時）, export
"""

import sys
import threading
import time
from contextlib import contextmanager

STAGES = (
    "probe_source",
    "prepare_audio",
    "sep_vocals",
    "sep_karaoke",
    "duet",
    "dereverb",
    "beat_grid",
    "analyze_key",
    "pad_stems",
    "main_midi",
    "backing_midi",
    "mix_mmo",
    "video",
    "export",
)

# 每個階段開始時的整體進度；階段內的進度換算到「這個階段開始 ~ 下一個階段開始」之間
STAGE_START = {
    "probe_source": 0.02,
    "prepare_audio": 0.05,
    "sep_vocals": 0.15,
    "sep_karaoke": 0.40,
    "duet": 0.50,
    "dereverb": 0.60,
    "beat_grid": 0.66,
    "analyze_key": 0.70,
    "pad_stems": 0.72,
    "main_midi": 0.76,
    "backing_midi": 0.86,
    "mix_mmo": 0.92,
    "video": 0.93,
    "export": 0.95,
}

# 會回報階段內進度的階段（其他階段的 step_fraction 一律是 None）
MEASURED_STAGES = frozenset({"sep_vocals", "sep_karaoke", "duet", "dereverb", "main_midi"})

_MIN_STEP = 0.01  # 階段內進度至少變化這麼多才送出
_MIN_INTERVAL = 0.1  # 秒；兩次送出的最短間隔（到 100% 時不受限）


def _stage_end(stage_key):
    later = STAGES[STAGES.index(stage_key) + 1 :]
    return STAGE_START[later[0]] if later else 1.0


def report_stage(progress, stage_key):
    """階段開始。會量進度的階段從 0 開始，其他階段的 step_fraction 是 None。"""
    if progress is not None:
        progress(STAGE_START[stage_key], stage_key, 0.0 if stage_key in MEASURED_STAGES else None)


class StepProgress:
    """
    階段內的進度：呼叫 reporter(f)，f 在 0~1 之間。只會往前（不倒退），而且有節流。
    sub(lo, hi) 把一段子工作（例如兩軌去混響的其中一軌）對應到 lo~hi，與本體共用狀態。
    """

    def __init__(self, progress, stage_key, lo=0.0, hi=1.0, _state=None):
        self._progress = progress
        self._stage = stage_key
        self._lo = lo
        self._hi = hi
        self._state = _state if _state is not None else {"sent": 0.0, "at": 0.0, "lock": threading.Lock()}

    def sub(self, lo, hi):
        span = self._hi - self._lo
        return StepProgress(self._progress, self._stage, self._lo + span * lo, self._lo + span * hi, self._state)

    def __call__(self, fraction):
        if self._progress is None:
            return
        value = self._lo + (self._hi - self._lo) * min(max(float(fraction), 0.0), 1.0)
        state = self._state
        with state["lock"]:
            now = time.monotonic()
            gained = value - state["sent"]
            if gained <= 0 or (value < 1.0 and (gained < _MIN_STEP or now - state["at"] < _MIN_INTERVAL)):
                return
            state["sent"], state["at"] = value, now
        start = STAGE_START[self._stage]
        self._progress(start + (_stage_end(self._stage) - start) * value, self._stage, value)


# ---------------------------------------------------------------------------
# audio-separator 的分塊迴圈
# ---------------------------------------------------------------------------
# audio-separator 各架構在模型推論的分塊迴圈外包一層 tqdm（模組層級的 `tqdm` 名稱）。
# 分離時把這個名稱換成 _LoopProgress：照樣逐項走訪，並把「做完幾塊 / 總塊數」回報出去
# （也順便不再往 stderr 印進度條）。
_SEPARATOR_MODULES = (
    "audio_separator.separator.architectures.mdx_separator",
    "audio_separator.separator.architectures.mdxc_separator",
    "audio_separator.separator.architectures.vr_separator",
    "vopre_sidecar.stem_fission_vendor.pipeline",
)
# 不是模型推論的迴圈（VR 逐頻帶算頻譜，很快），不回報
_SKIP_CALLERS = frozenset({"loading_mix"})


class _LoopProgress:
    """tqdm 的最小替身：支援 tqdm(iterable)、tqdm(total=...) + update()、with 與 close()。"""

    reporter = None  # 由 separator_progress 設定

    def __init__(self, iterable=None, total=None, *_args, **_kwargs):
        self._iterable = iterable
        if total is None and iterable is not None:
            try:
                total = len(iterable)
            except TypeError:
                total = None
        self.total = total
        self.n = 0
        caller = sys._getframe(1).f_code.co_name
        self._report = None if caller in _SKIP_CALLERS else type(self).reporter

    def __iter__(self):
        for item in self._iterable:
            yield item
            self.update(1)

    def __len__(self):
        return self.total or 0

    def __enter__(self):
        return self

    def __exit__(self, *_exc):
        self.close()
        return False

    def update(self, n=1):
        self.n += n
        if self._report is not None and self.total:
            self._report(self.n / self.total)

    def close(self):
        pass

    def set_description(self, *_args, **_kwargs):
        pass

    def set_postfix(self, *_args, **_kwargs):
        pass

    def refresh(self, *_args, **_kwargs):
        pass


_patch_lock = threading.Lock()


@contextmanager
def separator_progress(reporter):
    """在這段期間，audio-separator 的分塊迴圈把進度回報給 reporter（StepProgress 或 None）。"""
    import importlib

    with _patch_lock:
        loop_cls = type("_Loop", (_LoopProgress,), {"reporter": reporter})
        saved = []
        for name in _SEPARATOR_MODULES:
            try:
                module = importlib.import_module(name)
            except Exception:  # 少了某個架構（或它的相依套件）不影響其他架構
                continue
            if hasattr(module, "tqdm"):
                saved.append((module, module.tqdm))
                module.tqdm = loop_cls
        try:
            yield
        finally:
            for module, original in saved:
                module.tqdm = original

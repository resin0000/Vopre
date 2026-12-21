"""
GAME (openvpi/GAME, MIT License) ONNX 推論模組。

流程：encoder -> segmenter (D3PM 多步取樣出音符邊界) -> bd2dur -> estimator (音高與有聲判斷)。
參數採官方預設值，介面定義見官方 ONNX.md。

模型由前端下載（見 models.py 的目錄），這裡不連網：直接從官方釋出的 zip 讀取，
不必解壓；舊版解壓好的資料夾（GAME-1.0.3-<size>-onnx/）仍可使用，而且優先。
"""
import json
import os
import posixpath
import zipfile

import librosa
import numpy as np
import onnxruntime as ort

from .device_utils import resolve_onnx_providers

_RELEASE = "https://github.com/openvpi/GAME/releases/download/v1.0.3"
# size / sha256：GitHub 釋出資產公布的值（api.github.com/repos/openvpi/GAME/releases/tags/v1.0.3）
GAME_MODEL_VARIANTS = {
    "small": {
        "folder": "GAME-1.0.3-small-onnx",
        "url": f"{_RELEASE}/GAME-1.0.3-small-onnx.zip",
        "size": 45676364,
        "sha256": "00ba0c64115b6b874d9ea4afd3e6cf822abda2a04e52569233b0a044fd40e4e8",
    },
    "medium": {
        "folder": "GAME-1.0.3-medium-onnx",
        "url": f"{_RELEASE}/GAME-1.0.3-medium-onnx.zip",
        "size": 179775226,
        "sha256": "5b7a21e64c6310efac399f5d12838fffa70565be162436b5a4a65f290721e7d8",
    },
    "large": {
        "folder": "GAME-1.0.3-large-onnx",
        "url": f"{_RELEASE}/GAME-1.0.3-large-onnx.zip",
        "size": 361619205,
        "sha256": "8a5480539fe7d995800dc0efe149b83a1cd4f4e4a36aa2a1f7665f1765dcac08",
    },
}
DEFAULT_GAME_MODEL_SIZE = "small"
_SESSIONS = ("encoder", "segmenter", "bd2dur", "estimator")
REQUIRED_ONNX_FILES = ("config.json", *(f"{name}.onnx" for name in _SESSIONS))

SEG_THRESHOLD = 0.2
SEG_RADIUS_SEC = 0.02
SEG_STEPS = 8
EST_THRESHOLD = 0.2


def normalize_game_size(model_size):
    size = str(model_size or DEFAULT_GAME_MODEL_SIZE).strip().lower()
    return size if size in GAME_MODEL_VARIANTS else DEFAULT_GAME_MODEL_SIZE


def get_game_model_dir(model_root, model_size=DEFAULT_GAME_MODEL_SIZE):
    size = normalize_game_size(model_size)
    return os.path.join(model_root, GAME_MODEL_VARIANTS[size]["folder"])


def game_zip_name(model_size):
    """官方釋出 zip 的檔名，也是它在 models 資料夾裡的位置。"""
    return posixpath.basename(GAME_MODEL_VARIANTS[normalize_game_size(model_size)]["url"])


def _folder_complete(model_dir):
    return all(os.path.isfile(os.path.join(model_dir, fname)) for fname in REQUIRED_ONNX_FILES)


def is_game_model_installed(model_root, model_size):
    """解壓好的資料夾完整，或官方 zip 在 models 資料夾裡。"""
    return _folder_complete(get_game_model_dir(model_root, model_size)) or os.path.isfile(
        os.path.join(model_root, game_zip_name(model_size))
    )


def _load_model_files(model_root, model_size):
    """回傳 (config, {session 名稱: onnx 路徑或內容})；有解壓好的資料夾就用，否則直接讀 zip。"""
    model_dir = get_game_model_dir(model_root, model_size)
    if _folder_complete(model_dir):
        with open(os.path.join(model_dir, "config.json"), encoding="utf8") as f:
            config = json.load(f)
        return config, {name: os.path.join(model_dir, f"{name}.onnx") for name in _SESSIONS}

    zip_path = os.path.join(model_root, game_zip_name(model_size))
    if not os.path.isfile(zip_path):
        raise FileNotFoundError(f"GAME model {model_size} is not installed: {zip_path}")
    with zipfile.ZipFile(zip_path) as zf:
        by_dir = {}
        for info in zf.infolist():
            if not info.is_dir():
                folder, name = posixpath.split(info.filename)
                by_dir.setdefault(folder, {})[name] = info
        members = next((m for m in by_dir.values() if all(f in m for f in REQUIRED_ONNX_FILES)), None)
        if members is None:
            raise RuntimeError(f"{zip_path} does not contain {REQUIRED_ONNX_FILES}")
        config = json.loads(zf.read(members["config.json"]).decode("utf8"))
        return config, {name: zf.read(members[f"{name}.onnx"]) for name in _SESSIONS}


def _slice_waveform(y, sr, top_db=40.0, max_sec=15.0, min_sec=5.0, tiny_sec=0.35):
    """
    依靜音切成 5~15 秒區段，回傳 [(起始取樣點, 結束取樣點)]。
    - 超過 max_sec 仍無靜音時，在範圍內能量最低處切開，避免注意力層吃光 VRAM。
    - 小於 tiny_sec（0.35s）的極短尾音／起音片段不丟棄，而是合併入相鄰區段，
      保持精確時間軸對齊；若前後相距過遠則擴展窗口或保留原片段。
    """
    n_samples = len(y)
    if n_samples == 0:
        return []

    hop = 512
    rms = librosa.feature.rms(y=y, frame_length=min(2048, max(512, n_samples)), hop_length=hop)[0]
    threshold = 10.0 ** (-top_db / 20.0)
    silent = rms < threshold
    n = len(rms)
    max_f = max(1, int(max_sec * sr / hop))
    min_f = max(1, int(min_sec * sr / hop))
    min_gap_f = max(1, int(0.3 * sr / hop))

    cuts = [0]
    i = 0
    while i < n:
        if silent[i]:
            j = i
            while j < n and silent[j]:
                j += 1
            mid = (i + j) // 2
            if (j - i) >= min_gap_f and (mid - cuts[-1]) >= min_f:
                cuts.append(mid)
            i = j
        else:
            i += 1
    cuts.append(n)

    bounds = []
    for start, end in zip(cuts[:-1], cuts[1:]):
        while end - start > max_f:
            lo = start + max(1, max_f // 2)
            hi = min(end, start + max_f)
            if lo >= hi:
                break
            cut = lo + int(np.argmin(rms[lo:hi]))
            bounds.append((start, cut))
            start = cut
        bounds.append((start, end))

    raw_slices = [
        (s * hop, min(e * hop, n_samples))
        for s, e in bounds
        if e > s and np.any(~silent[s:e])
    ]
    if not raw_slices:
        return []

    # 1. 合併極短片段 (< tiny_sec)，避免丟失收尾氣音或短起音
    tiny_samples = int(round(tiny_sec * sr))
    max_samples = int(round(max_sec * sr))
    min_samples = int(round(min_sec * sr))
    tiny_merge_cap = int(round((max_sec + 3.0) * sr))

    merged = []
    pending_head = None
    for s, e in raw_slices:
        if (e - s) < tiny_samples:
            if merged and (e - merged[-1][0]) <= tiny_merge_cap:
                merged[-1] = (merged[-1][0], e)
            elif pending_head is None:
                pending_head = (s, e)
            else:
                pending_head = (pending_head[0], e)
            continue

        if pending_head is not None:
            if (e - pending_head[0]) <= tiny_merge_cap:
                s = pending_head[0]
            else:
                merged.append(pending_head)
            pending_head = None
        merged.append((s, e))

    if pending_head is not None:
        if merged and (pending_head[1] - merged[-1][0]) <= tiny_merge_cap:
            merged[-1] = (merged[-1][0], pending_head[1])
        else:
            merged.append(pending_head)

    # 2. 鄰近短片段在總長 <= max_sec 範圍內貪婪合併，讓切片更接近 5~15s 目標區間
    consolidated = [merged[0]]
    for s, e in merged[1:]:
        ps, pe = consolidated[-1]
        if ((pe - ps) < min_samples or (e - s) < min_samples) and (e - ps) <= max_samples:
            consolidated[-1] = (ps, e)
        else:
            consolidated.append((s, e))

    return consolidated


_GAME_SESSION_CACHE = {}


def release_game_sessions(keep_dml=True):
    """釋放非 DirectML 的 GAME ONNX session，避免進入和聲轉譜時仍佔用 GPU VRAM。"""
    for key in list(_GAME_SESSION_CACHE):
        providers_key = key[2]
        if keep_dml and any(p[0] == "DmlExecutionProvider" for p in providers_key):
            continue
        _GAME_SESSION_CACHE.pop(key, None)


class GameExtractor:
    def __init__(
        self,
        model_root,
        language=0,
        use_gpu=True,
        model_size=DEFAULT_GAME_MODEL_SIZE,
        batch_size=1,
    ):
        """language: 0 = 不指定，其餘代碼見模型 config.json；model_size: 'small' / 'medium' / 'large'。"""
        self.model_size = normalize_game_size(model_size)
        self.batch_size = max(1, int(batch_size or 1))
        self.config, model_files = _load_model_files(model_root, self.model_size)
        self.sr = self.config["samplerate"]
        self.radius = max(1, round(SEG_RADIUS_SEC / self.config["timestep"]))
        self.language = int(language or 0)

        providers = resolve_onnx_providers(use_gpu=use_gpu)
        self._is_dml = any((p[0] if isinstance(p, tuple) else p) == "DmlExecutionProvider" for p in providers)
        # DmlExecutionProvider tuple 包含 dict，需轉成可雜湊的 cache key
        providers_key = tuple(
            (p[0], tuple(sorted(p[1].items()))) if isinstance(p, tuple) else str(p)
            for p in providers
        )
        cache_key = (os.path.realpath(model_root), self.model_size, providers_key)
        cached = _GAME_SESSION_CACHE.get(cache_key)
        if cached is not None:
            self.sessions = cached
        else:
            sess_options = ort.SessionOptions()
            sess_options.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
            sess_options.enable_mem_pattern = False
            sess_options.enable_cpu_mem_arena = False
            self.sessions = {
                name: ort.InferenceSession(model, sess_options=sess_options, providers=providers)
                for name, model in model_files.items()
            }
            _GAME_SESSION_CACHE[cache_key] = self.sessions

    def _run(self, name, **feeds):
        session = self.sessions[name]
        # 只送模型實際宣告的輸入（部分匯出版本沒有 language / t）
        wanted = {i.name for i in session.get_inputs()}
        return session.run(None, {k: v for k, v in feeds.items() if k in wanted})

    def infer_batch(self, waveforms):
        """對多段波形做等長補零批次推論，回傳每段的 (scores, durations, voiced_mask)。"""
        if not waveforms:
            return []

        ort.set_seed(0)  # D3PM 取樣帶亂數，每批固定種子讓相同輸入得到可重現結果
        bsz = len(waveforms)
        max_len = max(max(len(w) for w in waveforms), 2048)
        padded = np.zeros((bsz, max_len), dtype=np.float32)
        durations_in = np.empty((bsz,), dtype=np.float32)
        for idx, w in enumerate(waveforms):
            n = len(w)
            padded[idx, :n] = w
            durations_in[idx] = max(n, 1) / float(self.sr)

        x_seg, x_est, mask_t = self._run("encoder", waveform=padded, duration=durations_in)
        known = np.zeros_like(mask_t)
        lang_arr = np.full((bsz,), self.language, dtype=np.int64)

        boundaries = known
        steps = SEG_STEPS if self.config.get("loop") else 1
        for step in range(steps):
            boundaries = self._run(
                "segmenter",
                x_seg=x_seg,
                language=lang_arr,
                known_boundaries=known,
                prev_boundaries=boundaries,
                t=np.full((bsz,), step / SEG_STEPS, dtype=np.float32),
                maskT=mask_t,
                threshold=np.array(SEG_THRESHOLD, dtype=np.float32),
                radius=np.array(self.radius, dtype=np.int64),
            )[0]

        durations, mask_n = self._run("bd2dur", boundaries=boundaries, maskT=mask_t)
        presence, scores = self._run(
            "estimator",
            x_est=x_est,
            boundaries=boundaries,
            maskT=mask_t,
            maskN=mask_n,
            threshold=np.array(EST_THRESHOLD, dtype=np.float32),
        )

        results = []
        for idx in range(bsz):
            valid = mask_n[idx].astype(bool)
            results.append((scores[idx][valid], durations[idx][valid], presence[idx][valid].astype(bool)))
        return results

    def _infer_chunk(self, waveform):
        return self.infer_batch([waveform])[0]

    def extract(self, wav_path, on_progress=None):
        """
        回傳 [(start_sec, end_sec, midi_pitch_float)]，不含休止符，依時間排序。
        on_progress(f)：每做完一段就以「已處理的音訊長度比例」回報（可省略）。
        """
        y, _ = librosa.load(wav_path, sr=self.sr, mono=True)
        y = y.astype(np.float32, copy=False)
        max_sec = 15.0 if getattr(self, "_is_dml", False) else 30.0
        slices = _slice_waveform(y, self.sr, max_sec=max_sec)
        if not slices:
            return []

        # 依切片長度分桶批次推論（避免長短混排浪費補零運算），最後還原原始時間順序
        indexed_slices = sorted(enumerate(slices), key=lambda kv: kv[1][1] - kv[1][0])
        per_slice_results = [None] * len(slices)
        total = sum(end - start for start, end in slices) or 1
        done = 0

        for i in range(0, len(indexed_slices), self.batch_size):
            batch_items = indexed_slices[i:i + self.batch_size]
            batch_wavs = [y[s:e] for _, (s, e) in batch_items]
            batch_out = self.infer_batch(batch_wavs)
            for (orig_idx, _), res in zip(batch_items, batch_out):
                per_slice_results[orig_idx] = res
            done += sum(len(w) for w in batch_wavs)
            if on_progress is not None:
                on_progress(done / total)

        notes = []
        for (start, end), (pitches, durs, voiced) in zip(slices, per_slice_results):
            limit = end / self.sr
            t = start / self.sr
            for pitch, dur, is_note in zip(pitches, durs, voiced):
                t_end = min(t + float(dur), limit)
                if is_note and t_end - t >= 0.03:
                    notes.append((t, t_end, float(pitch)))
                t = t_end
        return notes

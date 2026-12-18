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


def _slice_waveform(y, sr, top_db=40.0, max_sec=30.0, min_sec=5.0):
    """
    依靜音切成數段，回傳 [(起始取樣點, 結束取樣點)]。
    超過 max_sec 仍無靜音時，在範圍內能量最低處切開，避免注意力層吃光 VRAM。
    """
    hop = 512
    rms = librosa.feature.rms(y=y, frame_length=2048, hop_length=hop)[0]
    threshold = 10.0 ** (-top_db / 20.0)
    silent = rms < threshold
    n = len(rms)
    max_f = int(max_sec * sr / hop)
    min_f = int(min_sec * sr / hop)
    min_gap_f = int(0.3 * sr / hop)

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
            lo, hi = start + max_f // 2, start + max_f
            cut = lo + int(np.argmin(rms[lo:hi]))
            bounds.append((start, cut))
            start = cut
        bounds.append((start, end))

    return [
        (s * hop, min(e * hop, len(y)))
        for s, e in bounds
        if np.any(~silent[s:e])
    ]


class GameExtractor:
    def __init__(self, model_root, language=0, use_gpu=True, model_size=DEFAULT_GAME_MODEL_SIZE):
        """language: 0 = 不指定，其餘代碼見模型 config.json；model_size: 'small' / 'medium' / 'large'。"""
        self.model_size = normalize_game_size(model_size)
        self.config, model_files = _load_model_files(model_root, self.model_size)
        self.sr = self.config["samplerate"]
        self.radius = max(1, round(SEG_RADIUS_SEC / self.config["timestep"]))
        self.language = language

        wanted_providers = ("CUDAExecutionProvider", "CPUExecutionProvider") if use_gpu else ("CPUExecutionProvider",)
        providers = [p for p in wanted_providers if p in ort.get_available_providers()]
        if not providers:
            providers = ["CPUExecutionProvider"]
        ort.set_seed(0)  # D3PM 取樣帶亂數，固定種子讓同一輸入得到相同結果
        self.sessions = {
            name: ort.InferenceSession(model, providers=providers) for name, model in model_files.items()
        }

    def _run(self, name, **feeds):
        session = self.sessions[name]
        # 只送模型實際宣告的輸入（部分匯出版本沒有 language / t）
        wanted = {i.name for i in session.get_inputs()}
        return session.run(None, {k: v for k, v in feeds.items() if k in wanted})

    def _infer_chunk(self, waveform):
        duration = np.array([len(waveform) / self.sr], dtype=np.float32)
        x_seg, x_est, mask_t = self._run("encoder", waveform=waveform[None, :], duration=duration)
        # 沒有預先給定的邊界。官方 dur2bd 對單一區間的輸出即全 False，
        # 但它在 CUDA 上會因空陣列 ReduceSum 失敗，故直接建立。
        known = np.zeros_like(mask_t)

        boundaries = known
        for step in range(SEG_STEPS if self.config.get("loop") else 1):
            boundaries = self._run(
                "segmenter",
                x_seg=x_seg,
                language=np.array([self.language], dtype=np.int64),
                known_boundaries=known,
                prev_boundaries=boundaries,
                t=np.array([step / SEG_STEPS], dtype=np.float32),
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
        return scores[0], durations[0], presence[0] & mask_n[0]

    def extract(self, wav_path, on_progress=None):
        """
        回傳 [(start_sec, end_sec, midi_pitch_float)]，不含休止符，依時間排序。
        on_progress(f)：每做完一段就以「已處理的音訊長度比例」回報（可省略）。
        """
        y, _ = librosa.load(wav_path, sr=self.sr, mono=True)
        y = y.astype(np.float32)
        notes = []
        slices = _slice_waveform(y, self.sr)
        total = sum(end - start for start, end in slices) or 1
        done = 0
        for start, end in slices:
            done += end - start
            if end - start < 2048:
                continue
            limit = end / self.sr
            t = start / self.sr
            pitches, durs, voiced = self._infer_chunk(y[start:end])
            for pitch, dur, is_note in zip(pitches, durs, voiced):
                t_end = min(t + float(dur), limit)
                if is_note and t_end - t >= 0.03:
                    notes.append((t, t_end, float(pitch)))
                t = t_end
            if on_progress is not None:
                on_progress(done / total)
        return notes

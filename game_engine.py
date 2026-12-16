"""
GAME (openvpi/GAME, MIT License) ONNX 推論模組。

流程：encoder -> segmenter (D3PM 多步取樣出音符邊界) -> bd2dur -> estimator (音高與有聲判斷)。
參數採官方預設值，介面定義見官方 ONNX.md。
"""
import json
import os

import librosa
import numpy as np
import onnxruntime as ort

MODEL_NAME = "GAME-1.0.3-large-onnx"

SEG_THRESHOLD = 0.2
SEG_RADIUS_SEC = 0.02
SEG_STEPS = 8
EST_THRESHOLD = 0.2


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
    def __init__(self, model_root, language=0, use_gpu=True):
        """language: 0 = 不指定，其餘代碼見模型 config.json。"""
        model_dir = os.path.join(model_root, MODEL_NAME)
        config_path = os.path.join(model_dir, "config.json")
        if not os.path.exists(config_path):
            raise FileNotFoundError(
                f"找不到 GAME ONNX 模型，請解壓到 {model_dir}\nhttps://github.com/openvpi/GAME/releases"
            )
        with open(config_path, "r", encoding="utf8") as f:
            self.config = json.load(f)
        self.sr = self.config["samplerate"]
        self.radius = max(1, round(SEG_RADIUS_SEC / self.config["timestep"]))
        self.language = language

        wanted_providers = ("CUDAExecutionProvider", "CPUExecutionProvider") if use_gpu else ("CPUExecutionProvider",)
        providers = [p for p in wanted_providers if p in ort.get_available_providers()]
        if not providers:
            providers = ["CPUExecutionProvider"]
        ort.set_seed(0)  # D3PM 取樣帶亂數，固定種子讓同一輸入得到相同結果
        self.sessions = {
            name: ort.InferenceSession(os.path.join(model_dir, f"{name}.onnx"), providers=providers)
            for name in ("encoder", "segmenter", "bd2dur", "estimator")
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

    def extract(self, wav_path):
        """回傳 [(start_sec, end_sec, midi_pitch_float)]，不含休止符，依時間排序。"""
        y, _ = librosa.load(wav_path, sr=self.sr, mono=True)
        y = y.astype(np.float32)
        notes = []
        for start, end in _slice_waveform(y, self.sr):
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
        return notes

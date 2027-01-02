"""
和聲音符偵測引擎：Dettato（kobimusic/dettato，Apache-2.0）當骨架，Basic Pitch 的音當候補，通過把關才補進去。

流程（與 Basic Pitch 版共用前後的濾波與聲部分配，只換「偵測音符」這一步）：
1. detect_notes：Transcriber（約 15M）→ EvidenceRepairer（約 5M），輸出一般音符（不分樂器、不要鼓）
2. assign_velocities：Dettato 不輸出力度，這裡用「修復模型分數」與「音檔支持度」的排名平均當可信度，
   再對齊到 Basic Pitch 的力度分布；這樣 backing_filter 依力度判斷的三個濾波器（泛音鬼音、半音殘影、
   調外弱音）以及聲部數估計裡的泛音排除才有資訊可用（力度固定時它們全都不作動）
3. 骨架 = Dettato 的全部音（不做弱音刪除；實聽比較後，刪弱音或把弱音排後面都比不刪差）
4. fill_in_voices：骨架分完聲部後，Basic Pitch 獨有、音檔裡確實有能量、放得進某個聲部的音才補進去

權重由前端下載到 MODEL_DIR/dettato/（見 models.py），這裡只讀本機檔案，不連網路。
"""
from __future__ import annotations

import os

import librosa
import numpy as np
import pretty_midi
from scipy.stats import rankdata

from .vocal_postproc import note_in_intervals

# 和聲音域：與 Basic Pitch 設定（65–1400 Hz）一致
MIN_MIDI_PITCH = 36
MAX_MIDI_PITCH = 89

# 補音把關門檻（Wink 實聽選定；見 CHANGELOG）
FILL_MIN_SUPPORT = 0.45      # 音檔中該音高相對當下最強音高的能量比
FILL_MIN_DURATION_SEC = 0.12
FILL_MAX_STEP = 7            # 補進的音和同聲部前後鄰音（1 秒內）的最大音程（半音）
FILL_NEIGHBOUR_SEC = 1.0     # 同聲部裡隔這麼久以內的音才算「鄰音」
FILL_COVERED_OVERLAP = 0.5   # 骨架裡已有差 1 半音以內的音、重疊超過較短那顆的這個比例：不必補
FILL_GHOST_MARGIN_SEC = 0.5  # 查泛音鬼音時，前後多看這麼久的骨架音
FILL_LONE_COST = 6.0         # 沒有鄰音的聲部，當作要跳幾個半音來和其他聲部比
FILL_VELOCITY = 85
_LEGATO_SEC = 0.12           # 與 voice_assign 相同：前一音尾巴重疊不到這麼久視為連音換字
_MIN_NOTE_SEC = 0.07

# 沒有 Basic Pitch 候補可參考時，力度分布用這幾個分位點（取自 Basic Pitch 在實曲上的典型範圍）
_FALLBACK_VELOCITIES = (35, 60, 83, 100, 113)
_MIN_REFERENCE_NOTES = 10

DETTATO_MODEL_ID = "dettato"
# 固定在已驗證的 Hugging Face 版本（commit），避免上游更新權重後結果悄悄改變
_REPOS = {
    "dettato": ("kobimusic/dettato", "a0d1e354d282c4ed458b83b287065587979b053e"),
    "dettato-evidence": ("kobimusic/dettato-evidence", "5633f28ee330a48bc31bdd3f9f98bb1a71206141"),
}
_FILES = {
    ("dettato", "config.json"): (915, "d56621d0485d9372c96a5a49279217bed7848b3a6c0290af44caf9f63facb0ff"),
    ("dettato", "model.safetensors"): (61227952, "696d22c5341c6e3df1bdb5670cb7945b65aa36f06811dfa5dfe73dc06cd53be5"),
    ("dettato-evidence", "config.json"): (251, "5052292c6442556ffc86a849842b227f8a78a31580caa69b63057b2462c769cd"),
    ("dettato-evidence", "model.safetensors"): (19731388, "25f06767a6ad72a9d409701b11ae500bd54622b3d7ddde8dd51152a148a3833a"),
}
_MODELS = {}


def catalog_files() -> list[dict]:
    """models.catalog 用：要下載的檔案（url / path 相對於 models 資料夾 / size / sha256）。"""
    files = []
    for (repo_name, filename), (size, sha256) in _FILES.items():
        repo, revision = _REPOS[repo_name]
        files.append(
            {
                "url": f"https://huggingface.co/{repo}/resolve/{revision}/{filename}",
                "mirrors": [],
                "path": f"dettato/{repo_name}/{filename}",
                "size": size,
                "sha256": sha256,
            }
        )
    return files


def weights_root(model_dir: str) -> str:
    return os.path.join(model_dir, "dettato")


def is_installed(model_dir: str) -> bool:
    root = weights_root(model_dir)
    return all(os.path.isfile(os.path.join(root, repo_name, filename)) for repo_name, filename in _FILES)


# ---------------------------------------------------------------------------
# 偵測
# ---------------------------------------------------------------------------
def _device(use_gpu: bool) -> str:
    if not use_gpu:
        return "cpu"
    from dettato.pipeline import default_device

    return default_device()


def _load_models(model_dir: str, use_gpu: bool):
    device = _device(use_gpu)
    if device not in _MODELS:
        # dettato.hub 讀 DETTATO_WEIGHTS/<repo 名>/<檔名>，設了就完全不連 Hugging Face
        os.environ["DETTATO_WEIGHTS"] = weights_root(model_dir)
        from dettato.evidence import EvidenceRepairer
        from dettato.transcriber import Transcriber

        _MODELS[device] = (Transcriber.from_pretrained(device), EvidenceRepairer.from_pretrained(device))
    return _MODELS[device]


def release_models():
    """釋放 Dettato 模型與 CUDA 快取，避免後續與 Basic Pitch ONNX 同時佔用 VRAM。"""
    _MODELS.clear()
    try:
        import gc

        import torch

        gc.collect()
        if torch.cuda.is_available():
            torch.cuda.empty_cache()
        elif torch.backends.mps.is_available():
            torch.mps.empty_cache()
    except ImportError:
        pass


def detect_notes(wav_path, active_intervals, model_dir, use_gpu=True, min_duration_sec=_MIN_NOTE_SEC):
    """
    Dettato 對一個單聲道檔案偵測音符。只留和聲音域內、落在有聲區段的音。
    力度暫存修復模型的分數（0~1 → 1~127），合併左右聲道的重複音時會留下較高者；
    之後由 assign_velocities 換成真正的力度。
    """
    import torch
    from dettato import audio as A
    from dettato.pipeline import MIN_END_S, retune

    device = _device(use_gpu)
    transcriber, repairer = _load_models(model_dir, use_gpu)
    # hidden 緩衝每秒約佔 10 MB VRAM，長歌放進 GPU 會頂滿顯存掉速；放 host RAM 與 GPU 結果完全一致
    buf_device = "cpu" if device != "cpu" else None
    with torch.inference_mode():
        x = A.load(wav_path).at(16000)
        _, _, shift, ratio = retune.ratio(x)  # 偏離 A440 時先重取樣，結果再換算回原時間軸
        y = retune.resample(x, ratio) if shift else x
        maps, bufs = transcriber.run(y, hop_frac=0.25, batch=2, taps=("hidden",), buf_device=buf_device)
        rep, _, _ = repairer.from_run(transcriber, maps, bufs.pop("hidden"))
        del maps, bufs
    if device.startswith("cuda") and torch.cuda.is_available():
        torch.cuda.empty_cache()
    elif device == "mps":
        torch.mps.empty_cache()
    onsets, offsets, pitches = np.asarray(rep["onset"]), np.asarray(rep["offset"]), np.asarray(rep["pitch"])
    scores = np.asarray(rep["score"], dtype=float)
    if ratio != 1.0:
        onsets, offsets = onsets * ratio, offsets * ratio
    offsets = np.maximum(offsets, onsets + MIN_END_S)

    notes = []
    for start, end, pitch, score in zip(onsets, offsets, pitches, scores):
        start, end, pitch = float(start), float(end), int(pitch)
        if end - start < min_duration_sec or not (MIN_MIDI_PITCH <= pitch <= MAX_MIDI_PITCH):
            continue
        if not note_in_intervals(start, end, active_intervals):
            continue
        velocity = int(np.clip(round(float(score) * 127.0), 1, 127))
        notes.append(pretty_midi.Note(velocity=velocity, pitch=pitch, start=start, end=end))
    return notes


# ---------------------------------------------------------------------------
# 力度
# ---------------------------------------------------------------------------
def _rank01(values):
    """名次轉成 0~1（相同值取平均名次）；只有一個值時回傳 0.5。"""
    values = np.asarray(values, dtype=float)
    if len(values) < 2:
        return np.full(len(values), 0.5)
    return (rankdata(values) - 1.0) / (len(values) - 1.0)


def velocities_from_evidence(scores, supports, reference_velocities):
    """
    每顆音的力度（整數 1~127）：可信度 = 修復模型分數的名次與音檔支持度的名次的平均，
    再用「名次 → 參考力度分布的分位數」換算，使分布與 Basic Pitch 一致（濾波器的門檻是照它調的）。
    支持度是 NaN（音域外）的音以其餘音的中位數代替；沒有足夠的參考力度時用內建分位點。
    Wink 實測：這個可信度預測「Basic Pitch 也聽到這顆音」的 AUROC 0.86，
    單用修復模型分數 0.80、單用音檔支持度 0.82、響度 0.60。
    """
    scores = np.asarray(scores, dtype=float)
    supports = np.asarray(supports, dtype=float)
    if len(scores) == 0:
        return np.zeros(0, dtype=int)
    finite = supports[np.isfinite(supports)]
    supports = np.where(np.isfinite(supports), supports, float(np.median(finite)) if len(finite) else 0.5)
    confidence = _rank01(0.5 * (_rank01(scores) + _rank01(supports)))
    reference = np.asarray(reference_velocities, dtype=float)
    if len(reference) < _MIN_REFERENCE_NOTES:
        reference = np.asarray(_FALLBACK_VELOCITIES, dtype=float)
    return np.clip(np.round(np.quantile(reference, confidence)), 1, 127).astype(int)


def reference_velocities(candidates, supports, min_support=FILL_MIN_SUPPORT, min_duration=FILL_MIN_DURATION_SEC):
    """
    力度分布的參考：Basic Pitch 候補中「夠長、音檔裡確實聽得到」的那些音（與補音的前兩道把關相同）。
    全部候補含大量短碎音與弱音，中位數偏低（Wink：73）；這群才接近 Basic Pitch 實際會留下的音（Wink：83）。
    """
    supports = np.asarray(supports, dtype=float)
    return [
        c.velocity
        for c, s in zip(candidates, supports)
        if c.end - c.start >= min_duration and np.isfinite(s) and s >= min_support
    ]


def assign_velocities(notes, wav_path, reference_velocities, cqt_rel=None):
    """把 detect_notes 暫存的分數換成力度（就地修改）。wav_path 是前處理後的單聲道檔。"""
    if not notes:
        return
    scores = [n.velocity / 127.0 for n in notes]
    supports = note_support(wav_path, notes, cqt_rel=cqt_rel)
    for note, velocity in zip(notes, velocities_from_evidence(scores, supports, reference_velocities)):
        note.velocity = int(velocity)


# ---------------------------------------------------------------------------
# 補音
# ---------------------------------------------------------------------------
def _semitone_rel_cqt(wav_path):
    """計算音檔每半音相對當下最強半音的 CQT 振幅矩陣 (72, frames)，供候補與主音符共用。"""
    y, sr = librosa.load(wav_path, sr=22050, mono=True)
    cqt = np.abs(
        librosa.cqt(y, sr=sr, hop_length=512, fmin=librosa.midi_to_hz(24), n_bins=216, bins_per_octave=36)
    )
    semis = cqt.reshape(72, 3, -1).max(axis=1)
    return semis / (semis.max(axis=0, keepdims=True) + 1e-9)


def note_support(wav_path, notes, cqt_rel=None):
    """
    每顆音的「音檔支持度」：音符期間該半音的 CQT 能量 ÷ 同一時刻最強半音的能量，取平均（0~1）。
    音符落在 CQT 範圍（MIDI 24~95）以外時回傳 NaN。
    """
    if not notes:
        return np.zeros(0)
    sr, hop = 22050, 512
    rel = _semitone_rel_cqt(wav_path) if cqt_rel is None else cqt_rel
    frames = rel.shape[1]
    out = np.full(len(notes), np.nan)
    for i, n in enumerate(notes):
        a = int(n.start * sr / hop)
        b = min(frames, max(a + 1, int(n.end * sr / hop)))
        p = n.pitch - 24
        if 0 <= a < frames and 0 <= p < 72:
            out[i] = float(rel[p, a:b].mean())
    return out


def _overlap(a, b):
    return min(a.end, b.end) - max(a.start, b.start)


def fill_in_voices(
    voices,
    candidates,
    supports,
    is_ghost,
    min_support=FILL_MIN_SUPPORT,
    min_duration=FILL_MIN_DURATION_SEC,
    max_step=FILL_MAX_STEP,
):
    """
    把候補音（Basic Pitch）補進已分好的聲部（骨架，Dettato）。骨架的音完全不動。
    一顆候補要同時過這些關才補：
      音長 >= min_duration；音檔支持度 >= min_support；
      骨架裡沒有「差 1 半音以內、重疊過半」的音；is_ghost(候補, 附近骨架音) 不為真（泛音／次諧波鬼音）；
      某個聲部在該時段是空的、補進去不造成聲部交錯、且和同聲部前後鄰音（1 秒內）的音程 <= max_step。
    多個聲部可放時挑音高落差總和最小的。回傳 (新聲部列表, 統計 dict)。
    """
    voices = [list(lane) for lane in voices]
    stats = {"candidates": len(candidates), "short": 0, "weak": 0, "covered": 0, "ghost": 0, "no_lane": 0, "added": 0}
    for cand, support in sorted(zip(candidates, supports), key=lambda cs: cs[0].start):
        duration = cand.end - cand.start
        if duration < min_duration:
            stats["short"] += 1
            continue
        if np.isnan(support) or support < min_support:
            stats["weak"] += 1
            continue
        sounding = [m for lane in voices for m in lane if m.start < cand.end and m.end > cand.start]
        if any(abs(m.pitch - cand.pitch) <= 1 and _overlap(m, cand) > FILL_COVERED_OVERLAP * min(m.end - m.start, duration) for m in sounding):
            stats["covered"] += 1
            continue
        nearby = [m for lane in voices for m in lane if m.start < cand.end + FILL_GHOST_MARGIN_SEC and m.end > cand.start - FILL_GHOST_MARGIN_SEC]
        if is_ghost(cand, nearby):
            stats["ghost"] += 1
            continue
        best = None
        for v, lane in enumerate(voices):
            if any(m.start < cand.end - 0.02 and m.end > cand.start + _LEGATO_SEC for m in lane):
                continue
            crossing = any(
                (u < v and m.pitch < cand.pitch) or (u > v and m.pitch > cand.pitch)
                for u, other in enumerate(voices)
                if u != v
                for m in other
                if m.start < cand.end and m.end > cand.start + 0.02
            )
            if crossing:
                continue
            before = [m for m in lane if m.end <= cand.start + _LEGATO_SEC]
            after = [m for m in lane if m.start >= cand.end - _LEGATO_SEC]
            steps = []
            if before and cand.start - before[-1].end <= FILL_NEIGHBOUR_SEC:
                steps.append(abs(before[-1].pitch - cand.pitch))
            if after and after[0].start - cand.end <= FILL_NEIGHBOUR_SEC:
                steps.append(abs(after[0].pitch - cand.pitch))
            if steps and max(steps) > max_step:
                continue
            cost = sum(steps) if steps else FILL_LONE_COST
            if best is None or cost < best[0]:
                best = (cost, v)
        if best is None:
            stats["no_lane"] += 1
            continue
        voices[best[1]].append(pretty_midi.Note(FILL_VELOCITY, cand.pitch, cand.start, cand.end))
        voices[best[1]].sort(key=lambda m: m.start)
        stats["added"] += 1
    return voices, stats

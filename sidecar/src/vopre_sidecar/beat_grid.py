"""
拍點偵測與小節格線對齊。

1. 用 beat_this 模型找出每一拍與每小節第一拍（強拍）的時間
2. 用「所有拍點」做線性回歸，得到精確到小數的固定 BPM 與格線起點
3. 算出要在最前面補多少靜音，才能讓第一個強拍剛好落在小節線上
   （所有分軌、MIDI 都補同樣長度，拖進任何 DAW 從 0 開始放就會對齊格線）
"""
import os
import shutil
from dataclasses import dataclass

import librosa
import numpy as np
import soundfile as sf

from .config import BEAT_THIS_CHECKPOINT, clear_memory, torch_device
from .i18n import tr

BEATS_PER_BAR = 4          # 固定 4/4 拍
# 拍點分析演算法版本：改了偵測方式就把數字加一，快取裡舊版算出的 BPM 會自動重算
TEMPO_ANALYSIS_VERSION = 2
ANALYSIS_SR = 22050


MIN_BEATS = 8                      # 拍點比這少就不做分析或回歸
DEFAULT_BPM = 120.0                # 拍點太少時用的速度
TEMPO_SCAN_MIN_BPM = 50.0          # 先粗掃這個範圍，再在最佳值附近細掃
TEMPO_SCAN_MAX_BPM = 260.0
TEMPO_SCAN_STEP = 0.1
TEMPO_REFINE_SPAN = 0.2
TEMPO_REFINE_STEP = 0.005
OFF_GRID_TOLERANCE = 0.2           # 離格線超過幾拍的拍點不參加回歸
HALF_TIME_FROM_BPM = 146           # 這麼快以上附註半速，這麼慢以下附註倍速
DOUBLE_TIME_UP_TO_BPM = 78
STEADY_TEMPO_MIN_CONFIDENCE = 0.5  # 格線吻合度低於這個值，代表歌曲速度可能不固定


@dataclass
class TempoGrid:
    bpm: float                 # 精確到小數點後兩位
    first_downbeat_sec: float  # 原始音訊中第一個強拍的時間（秒）
    confidence: float = 1.0    # 格線吻合度（0~1），太低代表速度不固定、固定格線只能大致對齊


# ---------------------------------------------------------------------------
# 偵測
# ---------------------------------------------------------------------------
def _load_beat_model(device):
    """每首歌只用一次：用完就釋放（見 _detect_beats），不常駐佔用 VRAM 到後面的 MIDI 階段。"""
    from beat_this.inference import Audio2Beats

    # 只用 models 資料夾裡的檔案：傳 "final0" 給 beat_this 會讓它自己去下載
    if not os.path.isfile(BEAT_THIS_CHECKPOINT):
        raise FileNotFoundError(f"beat_this checkpoint is not installed: {BEAT_THIS_CHECKPOINT}")
    return Audio2Beats(checkpoint_path=BEAT_THIS_CHECKPOINT, device=device, dbn=False)


def _load_mix(stem_paths):
    """把三軌加回去當成原曲來偵測拍點（模型是用完整混音訓練的，給完整混音最準）。"""
    mix = None
    for p in stem_paths:
        y, _ = librosa.load(p, sr=ANALYSIS_SR, mono=True)
        if mix is None:
            mix = y
        else:
            n = max(len(mix), len(y))
            mix = np.pad(mix, (0, n - len(mix))) + np.pad(y, (0, n - len(y)))
    return mix if mix is not None else np.zeros(1, dtype=np.float32)


def _detect_beats(mix, use_gpu):
    """回傳 (拍點秒數陣列, 強拍秒數陣列)。beat_this 失敗時改用 librosa（就沒有強拍資訊）。"""
    model = None
    try:
        model = _load_beat_model(torch_device(use_gpu))
        beats, downbeats = model(mix, ANALYSIS_SR)
        return np.asarray(beats, dtype=float), np.asarray(downbeats, dtype=float)
    except Exception as exc:
        print(f"[警告] beat_this 拍點偵測失敗，改用 librosa：{exc}")
        _, beat_frames = librosa.beat.beat_track(y=mix, sr=ANALYSIS_SR)
        return librosa.frames_to_time(beat_frames, sr=ANALYSIS_SR), np.array([])
    finally:
        if model is not None:
            del model
            clear_memory()


def _grid_fit_scores(beats, bpms):
    """
    每個候選 BPM 的「格線吻合度」（0~1）：把每個拍點換算成它在該 BPM 格線上的相位，
    全部拍點的相位越一致（都落在格線上）分數越高。
    漏拍、多抓的半拍、奇數拍號造成的不規則小節都不會累積誤差，只會稍微拉低分數。
    """
    scores = np.empty(len(bpms))
    for i in range(0, len(bpms), 500):  # 分批計算，避免一次佔用太多記憶體
        periods = 60.0 / bpms[i:i + 500]
        phases = np.exp(2j * np.pi * beats[None, :] / periods[:, None])
        scores[i:i + 500] = np.abs(phases.mean(axis=1))
    return scores


def _fit_beat_grid(beats):
    """
    找出最吻合全部拍點的固定格線，回傳 (拍長秒數, 格線起點秒數, 吻合度 0~1)。
    1. 粗掃 50~260 BPM（每 0.1），再在最佳值附近細掃（每 0.005）
    2. 依最佳格線把每個拍點對到最近的格線編號，剔除離格線太遠的點，線性回歸得到精確值
    例：奇數拍號很多的歌，拍點常落在八分音符上，最吻合的就會是八分音符的速度（例如 236 而不是 118）。
    """
    coarse = np.arange(TEMPO_SCAN_MIN_BPM, TEMPO_SCAN_MAX_BPM, TEMPO_SCAN_STEP)
    best = coarse[np.argmax(_grid_fit_scores(beats, coarse))]
    fine = np.arange(best - TEMPO_REFINE_SPAN, best + TEMPO_REFINE_SPAN, TEMPO_REFINE_STEP)
    fine_scores = _grid_fit_scores(beats, fine)
    best_idx = int(np.argmax(fine_scores))
    period = 60.0 / fine[best_idx]
    confidence = float(fine_scores[best_idx])

    mean_phase = np.angle(np.mean(np.exp(2j * np.pi * beats / period)))
    origin = (mean_phase / (2 * np.pi)) * period
    grid_index = np.round((beats - origin) / period)
    keep = np.abs(beats - (origin + grid_index * period)) < OFF_GRID_TOLERANCE * period
    if np.sum(keep) >= MIN_BEATS:
        period, origin = np.polyfit(grid_index[keep], beats[keep], 1)
    return float(period), float(origin), confidence


def _downbeat_phase(downbeats, period, origin):
    """強拍落在格線的第幾拍（0~3）。沒有強拍資訊時當作第一拍就是強拍。"""
    if len(downbeats) == 0:
        return 0
    phases = np.round((downbeats - origin) / period).astype(int) % BEATS_PER_BAR
    return int(np.bincount(phases, minlength=BEATS_PER_BAR).argmax())


def detect_tempo_grid(stem_paths, use_gpu=True):
    """從三軌原始分軌偵測固定 BPM 與第一個強拍位置。"""
    mix = _load_mix(stem_paths)
    beats, downbeats = _detect_beats(mix, use_gpu)
    if len(beats) < MIN_BEATS:
        return TempoGrid(bpm=DEFAULT_BPM, first_downbeat_sec=0.0, confidence=0.0)

    period, origin, confidence = _fit_beat_grid(beats)
    phase = _downbeat_phase(downbeats, period, origin)
    bar_len = period * BEATS_PER_BAR
    first_downbeat = (origin + phase * period) % bar_len
    return TempoGrid(
        bpm=round(60.0 / period, 2),
        first_downbeat_sec=round(float(first_downbeat), 4),
        confidence=round(confidence, 3),
    )


def fmt_bpm(val):
    """120 → "120", 74.96 → "74.96"."""
    v = float(val)
    return str(int(round(v))) if abs(v - round(v)) < 0.005 else f"{v:.2f}"


def tempo_alt_bpm(bpm):
    """太快回傳半速參考、太慢回傳倍速參考；適中回傳 None。回傳 (標籤鍵, BPM)。"""
    bpm = float(bpm)
    if bpm >= HALF_TIME_FROM_BPM:
        return "half", round(bpm / 2.0, 2)
    if bpm <= DOUBLE_TIME_UP_TO_BPM:
        return "double", round(bpm * 2.0, 2)
    return None, None


def bpm_hint(bpm, confidence=1.0):
    """附加說明：太快或太慢附上半速／倍速參考；速度不固定時提醒格線僅供參考。"""
    notes = []
    kind, alt = tempo_alt_bpm(bpm)
    if kind == "half":
        notes.append(tr("bpm.half_time", bpm=fmt_bpm(alt)))
    elif kind == "double":
        notes.append(tr("bpm.double_time", bpm=fmt_bpm(alt)))
    if confidence < STEADY_TEMPO_MIN_CONFIDENCE:
        notes.append(tr("bpm.unsteady"))
    return tr("punct.list_separator").join(notes)


# ---------------------------------------------------------------------------
# 對齊
# ---------------------------------------------------------------------------
def compute_bar_padding(first_downbeat_sec, bpm):
    """
    要在最前面補幾秒靜音，第一個強拍才會剛好落在小節線上（0 ~ 不到一小節）。
    例：120 BPM（一小節 2 秒），強拍在 0.5 秒 → 補 1.5 秒，強拍移到 2.0 秒＝第 2 小節開頭。
    """
    bar_len = BEATS_PER_BAR * 60.0 / float(bpm)
    offset = float(first_downbeat_sec) % bar_len
    if offset < 0.005:
        return 0.0
    return round(bar_len - offset, 6)


_WAV_SUBTYPES = {"PCM_16", "PCM_24", "PCM_32", "FLOAT", "DOUBLE"}


def write_padded_wav(src_path, dst_path, pad_sec):
    """複製或轉存成 WAV，最前面補 pad_sec 秒靜音（支援 .flac 快取與 .wav 來源）。"""
    same_ext = os.path.splitext(src_path)[1].lower() == os.path.splitext(dst_path)[1].lower()
    if pad_sec <= 0 and same_ext:
        shutil.copy2(src_path, dst_path)
        return
    info = sf.info(src_path)
    subtype = info.subtype if info.subtype in _WAV_SUBTYPES else "PCM_24"
    data, sr = sf.read(src_path, dtype="float32", always_2d=True)
    if pad_sec > 0:
        silence = np.zeros((int(round(pad_sec * sr)), data.shape[1]), dtype=np.float32)
        data = np.concatenate([silence, data])
    sf.write(dst_path, data, sr, subtype=subtype)

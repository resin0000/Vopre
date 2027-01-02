"""
主唱音符轉譜後處理模組：
1. SwiftF0 與 TorchFCPE 雙 F0 交叉驗證 + 漢恩窗加權中位數
2. 音符頭尾無聲氣息修剪 + 極短噴麥／氣音過濾
3. 八度誤判修正（含奇次諧波防誤殺）與 1～4 半音雙 F0 共識微調
4. 調性輔助：音高落在兩個半音正中間時，優先選調內音
5. 長音同音連唱 RMS 谷底切分與選用性輕度節奏對齊
"""
from dataclasses import dataclass
from functools import lru_cache

import librosa
import numpy as np
import torch

from .config import torch_device


@dataclass
class VocalNote:
    """統一音符結構（對齊 bar-1 t=0 起算，支援主唱與和聲並可選附掛歌詞）。"""
    start: float
    end: float
    pitch: int
    velocity: int = 100
    lyric: str = ""

    def __post_init__(self):
        self.start = max(0.0, float(self.start))
        self.end = max(self.start + 1e-4, float(self.end))
        self.pitch = int(min(108, max(21, int(round(self.pitch)))))
        self.velocity = int(min(127, max(1, int(round(self.velocity)))))
        self.lyric = "" if self.lyric is None else str(self.lyric)


VALID_QUANTIZE_MODES = ("off", "soft", "smart")

# ---------------------------------------------------------------------------
# 調校數值。音高差的單位是半音；「有聲率」是音符期間偵測得到音高的時間比例，「信心」是 SwiftF0 給的（都是 0~1）
# ---------------------------------------------------------------------------
STEADY_NOTE_SEC = 0.12         # 夠長、音高可信的音；整首的中心音高只用這些算，更短的要再通過有聲率檢查
BREATH_MAX_VOICED = 0.25       # 短音的有聲率兩個模型都低於此值：爆破音或氣音，刪掉
NEIGHBOUR_NOTES = 3            # 判斷「前後文音高」時往前、往後各看幾顆音
NEIGHBOUR_MAX_OFFSET = 14.0    # 離中心音高這麼遠的鄰音不列入前後文

# 疑似混入和聲（只提醒，不改音）：各模型聽到的音高差在這個範圍內。差八度不算，那多半是誤判
CONFLICT_MIN_DIFF = 3.0
CONFLICT_MAX_DIFF = 9.0
CONFLICT_MIN_CONFIDENCE = 0.35       # SwiftF0 的結果要有這樣的信心與有聲率才拿來比
CONFLICT_MIN_VOICED_SWIFT = 0.45
CONFLICT_MIN_VOICED_FCPE = 0.50

# 規則 1：兩個 F0 模型一致時推翻 GAME 的音高
CONSENSUS_MIN_TRUST = 0.45           # 信心與有聲率都要到這裡，才看這兩個模型的意見
OCTAVE_TOLERANCE = 1.5               # 和 GAME 差 12 或 24 半音，誤差在此以內算八度誤判
OCTAVE_MIN_GAIN = 4.5                # 改過去後，要比原本更接近前後文這麼多才改
OCTAVE_LOW_MIN_ENERGY = 0.02         # 低八度的能量不到高八度的這個比例，
OCTAVE_LOW_MIN_THIRD_ENERGY = 0.35   # 而且它的第三泛音也不到高音第二泛音的這個比例：低八度不存在，不改
THIRD_HARMONIC = 19.01955            # 第三泛音比基音高幾個半音
SEMITONE_FIX_AGREEMENT = 0.45        # 改 1~4 半音的偏差要更嚴格：兩個模型相差在此以內，
SEMITONE_FIX_MIN_TRUST = 0.55        # 信心與有聲率都要到這裡
SEMITONE_FIX_MIN_DIFF = 1.0
SEMITONE_FIX_MAX_DIFF = 4.0

# 規則 2：低得離譜的音，往上救
LOW_OUTLIER_OFFSET = 9.0             # 比中心音高和前後文都低這麼多才檢查
LOW_CONFIRM_MIN_CONFIDENCE = 0.30    # 兩個模型都同意這個低音（信心、有聲率、誤差）就不動它
LOW_CONFIRM_MIN_VOICED = 0.40
LOW_CONFIRM_TOLERANCE = 1.5
LOW_RESCUE_MIN_RISE = 8.0            # YIN 聽到的音至少要高這麼多
LOW_RESCUE_ENERGY = 2.0              # 那個音的能量要是原音的幾倍
LOW_RESCUE_ENERGY_ALONE = 3.0        # 到這個倍數時，不必更接近前後文也改

# 規則 3：噴麥與雜音碎片，直接刪
PLOSIVE_OFFSET = 15.0                # 比中心音高低這麼多、
PLOSIVE_MAX_SEC = 0.20               # 比這短、
PLOSIVE_NEIGHBOUR_DROP = 14.0        # 又比前後兩顆音都低這麼多
PLOSIVE_YIN_OFFSET = 12.0            # YIN 聽到的音也在中心音高下方這麼遠（或聽不到音高）才刪

# 同音連唱：在音量谷底切開（音量都是相對這顆音的最大音量）
REARTICULATION_DIP = 0.22            # 低於此比例才算谷
REARTICULATION_RISE = 0.45           # 谷的前後都要回到此比例以上，才算重新唱起來
REARTICULATION_MIN_FRAMES = 10       # 每一刀之間至少隔幾格（一格 10 ms）

SOFT_QUANTIZE_MIN_NOTE_SEC = 0.04    # 柔順拉近後音符至少留這麼長


@dataclass(frozen=True)
class QuantizeConfig:
    """節奏量化設定（對應 data-model.md QuantizeConfig）。無效值改成安全的值；強度 0 就是 "off"。"""
    quantize_mode: str = "smart"
    quantize_strength: float = 0.0
    quantize_grid_div: int = 4

    def __post_init__(self):
        strength = min(0.8, max(0.0, float(self.quantize_strength)))
        mode = normalize_quantize_mode(self.quantize_mode) if strength > 0.0 else "off"
        grid_div = int(self.quantize_grid_div) if int(self.quantize_grid_div) in (4, 8, 16) else 4
        object.__setattr__(self, "quantize_mode", mode)
        object.__setattr__(self, "quantize_strength", strength)
        object.__setattr__(self, "quantize_grid_div", grid_div)

    def apply(self, notes, bpm):
        """對齊 [(開始秒, 結束秒, 音高), ...]：「智慧樂譜 DP」或「柔順拉近」。順序和數量不變。"""
        if not notes or self.quantize_mode == "off" or not bpm or float(bpm) <= 0.0:
            return list(notes)
        if self.quantize_mode == "smart":
            from .smart_quantize import quantize_notes_smart
            return quantize_notes_smart(
                notes,
                bpm=float(bpm),
                simplicity=strength_to_simplicity(self.quantize_strength),
                grid_div=self.quantize_grid_div,
            )
        return quantize_notes_soft(notes, bpm=bpm, strength=self.quantize_strength, grid_div=self.quantize_grid_div)


def normalize_quantize_mode(mode) -> str:
    """將量化模式字串正規化為 'off' | 'soft' | 'smart'，無效值安全退回 'smart'。"""
    if not mode:
        return "off"
    key = str(mode).strip().lower()
    return key if key in VALID_QUANTIZE_MODES else "smart"


def strength_to_simplicity(strength: float) -> float:
    """將介面量化強度 (0.0..0.8) 線性映射到智慧量化 simplicity ∈ [0.5, 4.0]。"""
    s = min(0.8, max(0.0, float(strength)))
    return 0.5 + (s / 0.8) * 3.5


NO_QUANTIZE = QuantizeConfig()


@lru_cache(maxsize=1)
def _get_swift_detector():
    import swift_f0
    return swift_f0.SwiftF0()


@lru_cache(maxsize=2)
def _get_fcpe_model(use_gpu=True):
    import torchfcpe
    device = torch_device(use_gpu)
    return torchfcpe.spawn_bundled_infer_model(device=device), device


def release_f0_models():
    """釋放 TorchFCPE 快取，在主唱轉譜結束後騰出 GPU VRAM。"""
    _get_fcpe_model.cache_clear()


def _extract_dual_f0(y16, sr=16000, use_gpu=True):
    """對 16 kHz 單聲道音訊同步抽取 SwiftF0 與 TorchFCPE 連續基頻軌跡。"""
    sw_res = None
    try:
        sw = _get_swift_detector().detect(y16, sr)
        sw_res = (sw.timestamps, sw.pitch_hz, sw.confidence)
    except Exception as exc:
        print(f"[警告] SwiftF0 輔助分析略過：{exc}")

    fcpe_res = None
    try:
        model, device = _get_fcpe_model(use_gpu=use_gpu)
        audio_t = torch.from_numpy(y16).float().unsqueeze(0).unsqueeze(-1).to(device)
        with torch.no_grad():
            f0_t = model.infer(
                audio_t,
                sr=sr,
                decoder_mode="local_argmax",
                threshold=0.006,
                f0_min=50.0,
                f0_max=1400.0,
                interp_uv=False,
            )
        fcpe_hz = f0_t.squeeze().detach().cpu().numpy()
        fcpe_t = np.arange(len(fcpe_hz), dtype=np.float64) * 0.01  # 10ms hop
        fcpe_res = (fcpe_t, fcpe_hz, None)
    except Exception as exc:
        print(f"[警告] TorchFCPE 輔助分析略過：{exc}")

    return sw_res, fcpe_res


def _hann_weighted_median(f0_track, start_t, end_t):
    """計算 [start_t, end_t] 區間的漢恩窗加權中位數 MIDI 音高，回傳 (median, mean_conf, voiced_ratio)。"""
    if f0_track is None:
        return None, 0.0, 0.0
    times, hz, conf = f0_track
    in_seg = (times >= start_t) & (times <= end_t)
    if not np.any(in_seg):
        return None, 0.0, 0.0

    hz_seg = hz[in_seg]
    voiced_ratio = float(np.mean(hz_seg > 0))
    c_seg = conf[in_seg] if conf is not None else None
    c_mean = float(np.mean(c_seg)) if c_seg is not None else voiced_ratio

    valid = hz_seg > 0
    if not np.any(valid):
        return None, c_mean, voiced_ratio

    hann = np.hanning(len(hz_seg)) if len(hz_seg) >= 3 else np.ones(len(hz_seg))
    base_w = c_seg if c_seg is not None else np.ones(len(hz_seg), dtype=np.float64)
    w_all = base_w * (0.25 + 0.75 * hann)

    midis = librosa.hz_to_midi(hz_seg[valid])
    w = w_all[valid]
    if np.sum(w) <= 0:
        w = np.ones_like(midis)

    order = np.argsort(midis)
    cum = np.cumsum(w[order])
    med = float(midis[order][np.searchsorted(cum, 0.5 * cum[-1])])
    return med, c_mean, voiced_ratio


def _trim_unvoiced_edges(f0_track, start_t, end_t, pad_sec=0.015, min_dur=0.04):
    """利用 F0 有聲遮罩修剪音符頭尾的無聲氣音／子音拖尾。"""
    if f0_track is None or (end_t - start_t) <= min_dur:
        return start_t, end_t
    times, hz, _ = f0_track
    mask = (times >= start_t) & (times <= end_t) & (hz > 0)
    if not np.any(mask):
        return start_t, end_t
    v_times = times[mask]
    new_s = max(start_t, float(v_times[0]) - pad_sec)
    new_e = min(end_t, float(v_times[-1]) + pad_sec)
    if (new_e - new_s) < min_dur:
        return start_t, end_t
    return new_s, new_e


def scale_at_time(time_sec, default_scale, scale_segments=None):
    """依音符所在時間取得對應的調內音級；有偵測到轉調區段時改用該段調性。"""
    if scale_segments:
        for seg_s, seg_e, seg_scale in scale_segments:
            if seg_s <= time_sec < seg_e:
                return seg_scale
    return default_scale


def _snap_pitch_to_scale(pitch_float, scale_pitch_classes, ambiguous_margin=0.38):
    """
    只在音高落於半音交界模糊地帶（離整數半音中心 > 0.38，即小數 .38~.62）且上下半音只有一個在調內時，
    才依調性決定歸屬；其餘音高單純四捨五入，避免把調外變化音（例如和聲小調導音）硬拉回調內。
    不知道調性時單純四捨五入。
    """
    rounded = float(round(pitch_float))
    if not scale_pitch_classes:
        return rounded
    if abs(float(pitch_float) - rounded) <= ambiguous_margin:
        return rounded
    lo = int(np.floor(pitch_float))
    hi = lo + 1
    if float(pitch_float) != lo:
        lo_in = (lo % 12) in scale_pitch_classes
        hi_in = (hi % 12) in scale_pitch_classes
        if lo_in != hi_in:
            return float(lo if lo_in else hi)
    return rounded


def _band_peak_energy(spec, freqs, midi_pitch):
    if midi_pitch is None:
        return 0.0
    hz = float(librosa.midi_to_hz(midi_pitch))
    idx = np.where((freqs >= hz * 0.93) & (freqs <= hz * 1.07))[0]
    return float(np.max(spec[idx])) if len(idx) else 0.0


def _analyze_segment_acoustics(y16, sr, start_t, end_t):
    """計算短音符區間的平均頻譜與 YIN 基頻估計，僅對少數疑難／跳音音符呼叫。"""
    s_idx = max(0, int(start_t * sr))
    e_idx = min(len(y16), max(s_idx + 1, int(end_t * sr)))
    seg = y16[s_idx:e_idx]
    if len(seg) < 512:
        return None, None, None

    fl = min(2048, len(seg))
    yin = librosa.yin(seg, fmin=75.0, fmax=1200.0, sr=sr, frame_length=fl)
    valid = yin[yin > 0]
    ym = float(np.median(librosa.hz_to_midi(valid))) if len(valid) else None

    n_fft = min(4096, max(512, 1 << (len(seg) - 1).bit_length()))
    n_fft = min(n_fft, len(seg))
    S = np.abs(librosa.stft(seg, n_fft=n_fft, hop_length=max(128, n_fft // 4)))
    spec = np.mean(S, axis=1)
    freqs = librosa.fft_frequencies(sr=sr, n_fft=n_fft)
    return ym, spec, freqs


def _split_on_rms_dips(y16, sr, start_t, end_t, pitch, min_note_sec=0.38):
    """
    同音連唱切分：長音符內若出現明顯的音量谷底、前後又重新唱起來，就在谷底切開。
    - 連續低於門檻的一段視為「一個谷」，只在谷裡最低的那一點下刀
    - 每一刀與前一刀、與音符結尾都至少相隔 100 ms，不會切出碎片
    """
    if (end_t - start_t) < min_note_sec:
        return [(start_t, end_t, pitch)]
    seg = y16[max(0, int(start_t * sr)):min(len(y16), int(end_t * sr))]
    hop = 160  # 10 ms
    if len(seg) < hop * 12:
        return [(start_t, end_t, pitch)]

    rms = librosa.feature.rms(y=seg, frame_length=512, hop_length=hop)[0]
    peak = float(np.max(rms))
    if peak < 1e-5:
        return [(start_t, end_t, pitch)]

    min_frames = REARTICULATION_MIN_FRAMES
    dip_level = REARTICULATION_DIP * peak
    rise_level = REARTICULATION_RISE * peak

    cuts = [0]
    i = min_frames
    while i < len(rms) - min_frames:
        if rms[i] > dip_level:
            i += 1
            continue
        valley_end = i
        while valley_end < len(rms) and rms[valley_end] <= dip_level:
            valley_end += 1
        cut = i + int(np.argmin(rms[i:valley_end]))
        far_enough = (cut - cuts[-1]) >= min_frames and (len(rms) - cut) >= min_frames
        if far_enough and np.max(rms[cuts[-1]:cut]) >= rise_level and np.max(rms[cut + 1:]) >= rise_level:
            cuts.append(cut)
        i = valley_end
    cuts.append(len(rms))

    dt = hop / sr
    return [
        (start_t + a * dt, min(end_t, start_t + b * dt), pitch)
        for a, b in zip(cuts[:-1], cuts[1:])
    ]


def quantize_notes_soft(notes, bpm, strength=0.35, grid_div=4):
    """
    依固定 BPM 把起音點往 1/16 拍格線拉近（strength=0 關閉、1 = 完全對齊）。
    輸入音訊已補過前置空白，第一小節從 0 秒開始，所以格線也從 0 秒起算。
    """
    if not notes or strength <= 0 or not bpm or bpm <= 0:
        return list(notes)
    step = (60.0 / float(bpm)) / float(grid_div)
    out = []
    for i, (s, e, p) in enumerate(notes):
        dur = max(SOFT_QUANTIZE_MIN_NOTE_SEC, e - s)
        target_s = round(s / step) * step
        new_s = max(0.0, s + strength * (target_s - s))
        if out and new_s < out[-1][1]:
            new_s = out[-1][1]
        new_e = max(new_s + SOFT_QUANTIZE_MIN_NOTE_SEC, new_s + dur)
        if i + 1 < len(notes):
            new_e = min(new_e, max(new_s + SOFT_QUANTIZE_MIN_NOTE_SEC, notes[i + 1][0]))
        out.append((new_s, new_e, p))
    return out


def note_in_intervals(start_t, end_t, intervals, min_overlap_ratio=0.35):
    """音符中點落在任一區間內，或與某區間重疊達音長的 35% 以上。"""
    if not intervals:
        return False
    dur = max(end_t - start_t, 1e-6)
    mid_t = 0.5 * (start_t + end_t)
    for seg_s, seg_e in intervals:
        if seg_s <= mid_t <= seg_e:
            return True
        overlap = max(0.0, min(end_t, seg_e) - max(start_t, seg_s))
        if (overlap / dur) >= min_overlap_ratio:
            return True
    return False


def _fmt_mmss(sec):
    total = max(0, int(round(sec)))
    return f"{total // 60}:{total % 60:02d}"


def _merge_conflict_ranges(events, max_gap_sec=3.5, min_count=2, min_span_sec=0.8):
    if not events:
        return []
    groups = [[events[0]]]
    for s, e in events[1:]:
        if s - groups[-1][-1][1] <= max_gap_sec:
            groups[-1].append((s, e))
        else:
            groups.append([(s, e)])

    ranges = []
    for g in groups:
        span = g[-1][1] - g[0][0]
        if len(g) >= min_count and span >= min_span_sec:
            ranges.append(f"{_fmt_mmss(g[0][0])}–{_fmt_mmss(g[-1][1])}")
    return ranges


def _f0_consensus_pitch(gp, sw_f0, fcpe_f0, local_ctx, y16, start_t, end_t, note_scale):
    """
    規則 1：兩個 F0 模型一致、但和 GAME 的音高 gp 不同時改用 F0 的（八度誤判 + 1~4 半音偏差）。
    sw_f0 / fcpe_f0：(音高, 信心, 有聲率)。不必改時回傳 None。
    """
    sm, sc, sv = sw_f0
    fm, _, fv = fcpe_f0
    if sm is None or fm is None or sc < CONSENSUS_MIN_TRUST or sv < CONSENSUS_MIN_TRUST or fv < CONSENSUS_MIN_TRUST:
        return None
    f0_cons = 0.5 * (sm + fm)
    diff = abs(gp - f0_cons)
    is_octave = (
        (abs(diff - 12.0) <= OCTAVE_TOLERANCE or abs(diff - 24.0) <= OCTAVE_TOLERANCE)
        and abs(sm - fm) <= OCTAVE_TOLERANCE
    )
    is_tight_semi = (
        abs(sm - fm) <= SEMITONE_FIX_AGREEMENT
        and sc >= SEMITONE_FIX_MIN_TRUST and sv >= SEMITONE_FIX_MIN_TRUST and fv >= SEMITONE_FIX_MIN_TRUST
        and (SEMITONE_FIX_MIN_DIFF <= diff <= SEMITONE_FIX_MAX_DIFF)
    )

    if is_octave and (abs(f0_cons - local_ctx) + OCTAVE_MIN_GAIN <= abs(gp - local_ctx)):
        if gp > f0_cons:
            _, spec, freqs = _analyze_segment_acoustics(y16, 16000, start_t, end_t)
            if spec is not None:
                e_low = _band_peak_energy(spec, freqs, f0_cons)
                e_high = _band_peak_energy(spec, freqs, gp)
                e_3low = _band_peak_energy(spec, freqs, f0_cons + THIRD_HARMONIC)
                e_2high = _band_peak_energy(spec, freqs, gp + 12.0)
                if (
                    e_low < OCTAVE_LOW_MIN_ENERGY * max(e_high, 1e-9)
                    and e_3low < OCTAVE_LOW_MIN_THIRD_ENERGY * max(e_2high, 1e-9)
                ):
                    return None  # 低八度幾乎沒有能量：GAME 是對的
        return _snap_pitch_to_scale(f0_cons, note_scale)
    if is_tight_semi:
        return _snap_pitch_to_scale(f0_cons, note_scale)
    return None


def _rescued_low_pitch(gp, sw_f0, fcpe_f0, center_pitch, local_ctx, y16, start_t, end_t, note_scale):
    """規則 2：比整首和前後都低很多的音，若 YIN 和頻譜都指向較高的音就改過去。不必改時回傳 None。"""
    sm, sc, sv = sw_f0
    fm, _, fv = fcpe_f0
    both_confirm_gp = (
        sm is not None and fm is not None
        and sc >= LOW_CONFIRM_MIN_CONFIDENCE and sv >= LOW_CONFIRM_MIN_VOICED and fv >= LOW_CONFIRM_MIN_VOICED
        and abs(sm - gp) <= LOW_CONFIRM_TOLERANCE and abs(fm - gp) <= LOW_CONFIRM_TOLERANCE
    )
    if gp > center_pitch - LOW_OUTLIER_OFFSET or gp > local_ctx - LOW_OUTLIER_OFFSET or both_confirm_gp:
        return None
    ym, spec, freqs = _analyze_segment_acoustics(y16, 16000, start_t, end_t)
    if ym is None or ym < gp + LOW_RESCUE_MIN_RISE or spec is None:
        return None
    e_gp = _band_peak_energy(spec, freqs, gp)
    e_ym = _band_peak_energy(spec, freqs, ym)
    if e_ym >= LOW_RESCUE_ENERGY * max(e_gp, 1e-9) and (
        abs(ym - local_ctx) <= abs(gp - local_ctx) or e_ym >= LOW_RESCUE_ENERGY_ALONE * max(e_gp, 1e-9)
    ):
        return _snap_pitch_to_scale(ym, note_scale)
    return None


def _is_low_plosive(gp, dur, center_pitch, prev_p, next_p, y16, start_t, end_t):
    """規則 3：孤立的極低頻短音，是噴麥或雜音碎片。"""
    if (
        gp > center_pitch - PLOSIVE_OFFSET
        or dur >= PLOSIVE_MAX_SEC
        or gp > prev_p - PLOSIVE_NEIGHBOUR_DROP
        or gp > next_p - PLOSIVE_NEIGHBOUR_DROP
    ):
        return False
    ym, _, _ = _analyze_segment_acoustics(y16, 16000, start_t, end_t)
    return ym is None or ym <= center_pitch - PLOSIVE_YIN_OFFSET


def refine_main_vocal_notes(
    notes,
    cleaned_wav_path,
    backing_active_intervals=None,
    use_gpu=True,
    scale_pitch_classes=None,
    scale_segments=None,
    bpm=None,
    quantize=NO_QUANTIZE,
):
    """
    對 GAME 產出的主唱音符 [(start_t, end_t, pitch), ...] 進行精煉：
    1. 短音有聲率過濾 + 頭尾無聲氣息修剪
    2. 雙 F0 共識修正（八度誤判 + 1~4 半音偏差），落在 .5 邊界時參考調內音
    3. 向下極端離群值救援（YIN + 頻譜能量比）與孤立極低頻噴麥剔除
    4. 長音同音連唱 RMS 谷底切分 + 選用性輕度拍點對齊（quantize：QuantizeConfig）
    回傳 (音符, 疑似混入和聲的時間區段)。
    """
    if not notes:
        return [], []

    y16, _ = librosa.load(cleaned_wav_path, sr=16000, mono=True)
    if len(y16) < 512:
        return list(notes), []

    sw_res, fcpe_res = _extract_dual_f0(y16, sr=16000, use_gpu=use_gpu)

    long_pitches = [float(p) for s, e, p in notes if (e - s) >= STEADY_NOTE_SEC]
    center_pitch = float(np.median(long_pitches if long_pitches else [float(p) for _, _, p in notes]))

    refined = []
    conflict_events = []

    for idx, (start_t, end_t, raw_pitch) in enumerate(notes):
        gp = float(raw_pitch)
        start_t, end_t = _trim_unvoiced_edges(fcpe_res or sw_res, start_t, end_t)
        dur = end_t - start_t

        nbrs = [
            float(notes[j][2])
            for j in range(max(0, idx - NEIGHBOUR_NOTES), min(len(notes), idx + NEIGHBOUR_NOTES + 1))
            if j != idx and abs(float(notes[j][2]) - center_pitch) < NEIGHBOUR_MAX_OFFSET
        ]
        local_ctx = float(np.median(nbrs)) if nbrs else center_pitch

        sw_f0 = sm, sc, sv = _hann_weighted_median(sw_res, start_t, end_t)
        fcpe_f0 = fm, _, fv = _hann_weighted_median(fcpe_res, start_t, end_t)

        # 短音有聲率過濾（剔除 Rap 爆破音／純氣音碎片）
        if dur < STEADY_NOTE_SEC and sv < BREATH_MAX_VOICED and fv < BREATH_MAX_VOICED:
            continue

        # 記錄疑似混入和聲的非八度音高分歧
        if backing_active_intervals and note_in_intervals(start_t, end_t, backing_active_intervals):
            cands = [gp]
            if sm is not None and sc >= CONFLICT_MIN_CONFIDENCE and sv >= CONFLICT_MIN_VOICED_SWIFT:
                cands.append(sm)
            if fm is not None and fv >= CONFLICT_MIN_VOICED_FCPE:
                cands.append(fm)
            if any(
                CONFLICT_MIN_DIFF <= abs(cands[a] - cands[b]) <= CONFLICT_MAX_DIFF
                for a in range(len(cands)) for b in range(a + 1, len(cands))
            ):
                conflict_events.append((start_t, end_t))

        note_scale = scale_at_time(0.5 * (start_t + end_t), scale_pitch_classes, scale_segments)

        pitch = _f0_consensus_pitch(gp, sw_f0, fcpe_f0, local_ctx, y16, start_t, end_t, note_scale)
        if pitch in (None, gp):
            pitch = _rescued_low_pitch(gp, sw_f0, fcpe_f0, center_pitch, local_ctx, y16, start_t, end_t, note_scale)
        if pitch in (None, gp):
            prev_p = float(notes[idx - 1][2]) if idx > 0 else center_pitch
            next_p = float(notes[idx + 1][2]) if idx + 1 < len(notes) else center_pitch
            if _is_low_plosive(gp, dur, center_pitch, prev_p, next_p, y16, start_t, end_t):
                continue
            # 沒被前面規則改過的音，也依調性吸附（GAME 原始音高是帶小數的）
            pitch = _snap_pitch_to_scale(gp, note_scale) if note_scale else gp
        refined.extend(_split_on_rms_dips(y16, 16000, start_t, end_t, pitch))

    return quantize.apply(refined, bpm), _merge_conflict_ranges(conflict_events)

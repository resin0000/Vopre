"""和聲 MIDI 音符過濾與立體聲寬度分析工具。"""
import os

import librosa
import numpy as np
import soundfile as sf
from scipy.signal import butter, sosfiltfilt

from .vocal_postproc import scale_at_time

ANALYSIS_SR = 16000

# 使用主唱／和聲特定音高的 CQT 振幅比 + 樂句中位數保護過濾主唱漏音
REMOVE_MAIN_BLEED = True

BLEED_CQT_SR = 22050
BLEED_CQT_HOP = 512
BLEED_CQT_FMIN_MIDI = 24
BLEED_CQT_N_NOTES = 72
BLEED_CQT_BINS_PER_SEMITONE = 3
# 以下比例是「和聲軌的振幅 ÷ 主唱軌的振幅」（同一個音高），規則見 _remove_main_vocal_bleed
BLEED_RATIO_HARD_UNISON = 0.12     # 同音高，低於此值一定是漏音
BLEED_RATIO_PHRASE_UNISON = 0.20   # 同音高，低於此值看前後的音決定
BLEED_PHRASE_WINDOW_SEC = 2.0
BLEED_RATIO_SEMITONE = 0.14        # 差 1 半音
BLEED_UNISON_MIN_OVERLAP = 0.65    # 和主唱重疊達音長的這個比例才算「同時」
BLEED_SEMITONE_MIN_OVERLAP = 0.70
BLEED_SEMITONE_MAX_SEC = 0.40      # 差 1 半音的只查比這短的音（滑音、抖音的殘影都很短）

# 泛音假音：Basic Pitch 把泛音當成另一顆音。比較的是力度
GHOST_UPPER_MAX_VELOCITY = 0.55    # 高 12 或 19 半音的音，力度不到低音的這個比例就刪
GHOST_UPPER_MIN_OVERLAP = 0.5
GHOST_LOWER_MAX_VELOCITY = 0.45    # 低 12 半音的音，力度不到高音的這個比例就刪
GHOST_LOWER_MIN_OVERLAP = 0.6

# 抖音殘影：緊貼主音、差 1 半音的弱音
CLASH_MIN_OVERLAP = 0.5
CLASH_MAX_VELOCITY = 0.72          # 力度不到主音的這個比例就刪
CLASH_SHORT_SEC = 0.18             # 比這短的音放寬到下面這個比例
CLASH_SHORT_MAX_VELOCITY = 0.85

# 調外雜音：門檻是「絕對力度」和「中位數力度 × 比例」取大的；越弱的音可以刪到越長
OFF_SCALE_WEAK_VELOCITY = 52.0
OFF_SCALE_WEAK_RATIO = 0.60
OFF_SCALE_WEAK_MAX_SEC = 0.25
OFF_SCALE_FAINT_VELOCITY = 46.0
OFF_SCALE_FAINT_RATIO = 0.48
OFF_SCALE_FAINT_MAX_SEC = 0.45

# 和聲是否左右分開錄：Side/Mid 能量比，要比主唱寬（殘響會讓兩軌一起變寬）
VOCAL_BAND_HZ = [150.0, 4000.0]
WIDE_MIN_WIDTH_ALONE = 0.35        # 沒有主唱可比時的門檻
WIDE_MIN_WIDTH = 0.30
WIDE_MIN_OVER_MAIN = 0.15          # 至少比主唱寬這麼多

_POLY_HARMONICS = (12, 19, 24, 28, 31, 36)  # 估聲部數時排除的上方泛音半音差
_POLY_HARM_VEL_RATIO = 0.60                  # 泛音力度低於基音此比例才不計入獨立聲部


def _segment_rms(y, sr, start_t, end_t):
    seg = y[max(0, int(start_t * sr)):max(int(end_t * sr), int(start_t * sr) + 1)]
    return float(np.sqrt(np.mean(seg ** 2))) if len(seg) else 0.0


def _filter_harmonic_ghosts(notes):
    """
    剔除泛音與次諧波假音符：
    - 高 12 或 19 半音（八度、八度+五度）且力度不到低音 0.55 倍 → 上方泛音假音
    - 低 12 半音且力度不到高音 0.45 倍 → 下方次諧波假音
    """
    notes = sorted(notes, key=lambda n: n.start)
    ghosts = set()
    for i, a in enumerate(notes):
        # 依開始時間排序後，只需要往後看「開始得比 a 結束早」的音，就涵蓋所有重疊組合
        for j in range(i + 1, len(notes)):
            b = notes[j]
            if b.start >= a.end:
                break
            for high_idx, high, low_idx, low in ((i, a, j, b), (j, b, i, a)):
                diff = high.pitch - low.pitch
                if diff not in (12, 19):
                    continue
                overlap = min(high.end, low.end) - max(high.start, low.start)
                if overlap >= GHOST_UPPER_MIN_OVERLAP * (high.end - high.start) and high.velocity < GHOST_UPPER_MAX_VELOCITY * low.velocity:
                    ghosts.add(high_idx)
                elif (
                    diff == 12
                    and overlap >= GHOST_LOWER_MIN_OVERLAP * (low.end - low.start)
                    and low.velocity < GHOST_LOWER_MAX_VELOCITY * high.velocity
                ):
                    ghosts.add(low_idx)
    return [n for idx, n in enumerate(notes) if idx not in ghosts]


def _filter_semitone_clashes(notes):
    """
    剔除人聲抖音／滑音造成的 ±1 半音殘影假音：
    Basic Pitch 遇到抖音時常在主音旁多吐一顆差 1 半音且較弱（或極短）的重疊假音。
    """
    notes = sorted(notes, key=lambda n: n.start)
    dropped = set()
    for i, a in enumerate(notes):
        if i in dropped:
            continue
        for j in range(i + 1, len(notes)):
            if j in dropped:
                continue
            b = notes[j]
            if b.start >= a.end:
                break
            if abs(a.pitch - b.pitch) != 1:
                continue
            overlap = min(a.end, b.end) - max(a.start, b.start)
            if overlap <= 0:
                continue
            a_score = (a.velocity, a.end - a.start)
            b_score = (b.velocity, b.end - b.start)
            if a_score <= b_score:
                weak_idx, weak, strong = i, a, b
            else:
                weak_idx, weak, strong = j, b, a
            weak_dur = max(weak.end - weak.start, 1e-6)
            if overlap >= CLASH_MIN_OVERLAP * weak_dur and (
                weak.velocity < CLASH_MAX_VELOCITY * strong.velocity
                or (weak_dur < CLASH_SHORT_SEC and weak.velocity < CLASH_SHORT_MAX_VELOCITY * strong.velocity)
            ):
                dropped.add(weak_idx)
                if weak_idx == i:
                    break
    return [n for idx, n in enumerate(notes) if idx not in dropped]


def _filter_out_of_scale_weak_notes(notes, scale_pitch_classes, scale_segments=None):
    """
    調性輔助過濾：只踢掉「不在該段調內、且明顯偏弱又短」的疑似分離殘留雜音；
    夠大聲或夠長的真實經過音／借用和弦／轉調音全數保留。
    """
    if not notes or (not scale_pitch_classes and not scale_segments):
        return notes
    median_vel = float(np.median([n.velocity for n in notes]))
    weak_vel = max(OFF_SCALE_WEAK_VELOCITY, OFF_SCALE_WEAK_RATIO * median_vel)
    very_weak_vel = max(OFF_SCALE_FAINT_VELOCITY, OFF_SCALE_FAINT_RATIO * median_vel)
    kept = []
    for n in notes:
        dur = n.end - n.start
        scale_set = scale_at_time(0.5 * (n.start + n.end), scale_pitch_classes, scale_segments)
        if scale_set and (n.pitch % 12) not in scale_set and (
            (n.velocity < weak_vel and dur < OFF_SCALE_WEAK_MAX_SEC)
            or (n.velocity < very_weak_vel and dur < OFF_SCALE_FAINT_MAX_SEC)
        ):
            continue
        kept.append(n)
    return kept


def _bleed_cqt_pair(backing_wav, main_wav):
    """計算和聲軌與主唱軌未正規化音檔的每半音 CQT 振幅，供主候補音與補音候補共用。"""
    def _semitone_cqt(wav_path):
        y, _ = librosa.load(wav_path, sr=BLEED_CQT_SR, mono=True)
        if not len(y):
            return np.zeros((BLEED_CQT_N_NOTES, 1), dtype=np.float32)
        cqt = np.abs(
            librosa.cqt(
                y,
                sr=BLEED_CQT_SR,
                hop_length=BLEED_CQT_HOP,
                fmin=float(librosa.midi_to_hz(BLEED_CQT_FMIN_MIDI)),
                n_bins=BLEED_CQT_N_NOTES * BLEED_CQT_BINS_PER_SEMITONE,
                bins_per_octave=12 * BLEED_CQT_BINS_PER_SEMITONE,
            )
        )
        return cqt.reshape(BLEED_CQT_N_NOTES, BLEED_CQT_BINS_PER_SEMITONE, -1).max(axis=1)

    return _semitone_cqt(backing_wav), _semitone_cqt(main_wav)


def _cqt_pitch_amp(cqt, pitch, start_t, end_t):
    midi_idx = int(pitch) - BLEED_CQT_FMIN_MIDI
    if not (0 <= midi_idx < cqt.shape[0]) or cqt.shape[1] == 0:
        return 0.0
    n_frames = cqt.shape[1]
    f0 = max(0, min(n_frames - 1, int(start_t * BLEED_CQT_SR / BLEED_CQT_HOP)))
    f1 = max(f0 + 1, min(n_frames, int(np.ceil(end_t * BLEED_CQT_SR / BLEED_CQT_HOP))))
    return float(np.mean(cqt[midi_idx, f0:f1]))


def _remove_main_vocal_bleed(notes, main_notes, backing_wav, main_wav, cqt_pair=None):
    """
    以特定音高的 CQT 振幅比剔除主唱漏音（不受同時發聲的真和聲總音量干擾）：
    - 與主唱同時、同音高且重疊 >= 65%：
      - 和聲 / 主唱振幅比 < 0.12 → 確定是主唱漏音
      - 0.12 <= 振幅比 < 0.20（灰色地帶）→ 若前後 ±2.0 秒內同音重疊音符的中位數也 < 0.20，視為漏音；否則保留真實雙軌齊唱
    - 與主唱同時、差 1 半音（滑音／抖音殘影）、短於 0.40s、重疊 >= 70% 且振幅比 < 0.14 → 主唱漏音
    """
    if not notes or not main_notes:
        return notes
    if cqt_pair is None:
        if not backing_wav or not os.path.exists(backing_wav) or not main_wav or not os.path.exists(main_wav):
            return notes
        cqt_b, cqt_m = _bleed_cqt_pair(backing_wav, main_wav)
    else:
        cqt_b, cqt_m = cqt_pair

    unison_ratios = {}
    semitone_bleed = set()
    mid_times = [(n.start + n.end) * 0.5 for n in notes]

    for idx, n in enumerate(notes):
        dur = max(n.end - n.start, 1e-4)
        for m in main_notes:
            if m.start >= n.end:
                break
            if m.end <= n.start:
                continue
            pitch_diff = abs(m.pitch - n.pitch)
            if pitch_diff > 1:
                continue
            overlap = min(n.end, m.end) - max(n.start, m.start)
            s, e = max(n.start, m.start), min(n.end, m.end)
            if pitch_diff == 0 and overlap >= BLEED_UNISON_MIN_OVERLAP * dur:
                em = _cqt_pitch_amp(cqt_m, m.pitch, s, e)
                if em > 1e-5:
                    unison_ratios[idx] = _cqt_pitch_amp(cqt_b, n.pitch, s, e) / em
                    break
            elif pitch_diff == 1 and dur < BLEED_SEMITONE_MAX_SEC and overlap >= BLEED_SEMITONE_MIN_OVERLAP * dur:
                em = _cqt_pitch_amp(cqt_m, m.pitch, s, e)
                if em > 1e-5 and (_cqt_pitch_amp(cqt_b, n.pitch, s, e) / em) < BLEED_RATIO_SEMITONE:
                    semitone_bleed.add(idx)
                    break

    kept = []
    for idx, n in enumerate(notes):
        if idx in semitone_bleed:
            continue
        ratio = unison_ratios.get(idx)
        if ratio is not None:
            if ratio < BLEED_RATIO_HARD_UNISON:
                continue
            if ratio < BLEED_RATIO_PHRASE_UNISON:
                t_i = mid_times[idx]
                local_ratios = [
                    r for j, r in unison_ratios.items()
                    if abs(mid_times[j] - t_i) <= BLEED_PHRASE_WINDOW_SEC
                ]
                if float(np.median(local_ratios)) < BLEED_RATIO_PHRASE_UNISON:
                    continue
        kept.append(n)
    return kept


def _bandpass_stereo_lr(wav_path):
    """讀取立體聲音檔一次並套用人聲頻段（150 Hz~4 kHz）帶通濾波，回傳 (sr, left, right) 或 None。"""
    if not wav_path or not os.path.exists(wav_path):
        return None
    y, sr = sf.read(wav_path, dtype="float32", always_2d=True)
    if y.shape[1] < 2 or len(y) < 32:
        return None
    sos = butter(4, VOCAL_BAND_HZ, btype="bandpass", fs=sr, output="sos")
    return sr, sosfiltfilt(sos, y[:, 0]), sosfiltfilt(sos, y[:, 1])


def _stereo_width(wav_path, spans, filtered_lr=None):
    """
    人聲頻段（150 Hz~4 kHz）的 Side/Mid 能量比，只計算 spans 時間範圍內。
    值越大代表左右差異越大；單聲道或無資料回傳 None。
    """
    if not spans:
        return None
    if filtered_lr is None:
        filtered_lr = _bandpass_stereo_lr(wav_path)
        if filtered_lr is None:
            return None
    sr, left, right = filtered_lr
    n_samples = len(left)
    mask = np.zeros(n_samples, dtype=bool)
    for s, e in spans:
        mask[max(0, int(s * sr)):min(n_samples, int(e * sr))] = True
    if not np.any(mask):
        return None
    l_seg, r_seg = left[mask], right[mask]
    mid = 0.5 * (l_seg + r_seg)
    side = 0.5 * (l_seg - r_seg)
    mid_energy = float(np.mean(mid ** 2))
    if mid_energy < 1e-10:
        return None
    return float(np.sqrt(np.mean(side ** 2) / mid_energy))


def _backing_is_wider_than_main(backing_wav, backing_notes, main_wav, main_notes, filtered_lr=None):
    """
    和聲是否有明顯的左右分軌。以主唱當基準：殘響會讓兩軌同時變寬，
    只有和聲明顯比主唱寬，才算真的有 L/R 分開錄的和聲。
    """
    backing_width = _stereo_width(backing_wav, [(n.start, n.end) for n in backing_notes], filtered_lr=filtered_lr)
    if backing_width is None:
        return False
    main_width = _stereo_width(main_wav, [(n.start, n.end) for n in (main_notes or [])])
    if main_width is None:
        return backing_width >= WIDE_MIN_WIDTH_ALONE
    return backing_width >= max(WIDE_MIN_WIDTH, main_width + WIDE_MIN_OVER_MAIN)


def _merge_into_sections(intervals, max_gap_sec=1.0):
    sections = []
    for s, e in intervals:
        if sections and s - sections[-1][1] < max_gap_sec:
            sections[-1] = (sections[-1][0], e)
        else:
            sections.append((s, e))
    return sections


def _clean_polyphony_grid(notes, dt=0.02, tail_trim=0.10, max_trim_frac=0.60):
    """
    計算每個時間格的「乾淨同時發聲數」：
    - 非對稱修剪音尾（最多 tail_trim、不超過音長 max_trim_frac），消掉殘響與連音換字拖尾，
      同時保留短和弦的起音重疊
    - 同時間格內若某音正好落在較強音的上方泛音（+12/+19/+24/+28/+31/+36）且力度低於其 60%，
      僅在估計聲部數時不計入獨立聲部（不刪除 MIDI 裡的音符）
    """
    if not notes:
        return np.zeros(1, dtype=np.int32)
    grid_len = int(np.ceil(max(n.end for n in notes) / dt)) + 1
    frames = [[] for _ in range(grid_len)]
    for n in notes:
        dur = n.end - n.start
        trimmed_end = n.end - min(tail_trim, max_trim_frac * dur)
        s_i = int(np.ceil(n.start / dt))
        e_i = int(np.floor(trimmed_end / dt))
        if e_i <= s_i and dur >= 0.05:
            s_i = int(round(n.start / dt))
            e_i = min(grid_len, s_i + 1)
        for t in range(max(0, s_i), min(grid_len, e_i)):
            frames[t].append((n.pitch, n.velocity))

    poly = np.zeros(grid_len, dtype=np.int32)
    for t, items in enumerate(frames):
        if len(items) <= 1:
            poly[t] = len(items)
            continue
        by_pitch = {}
        for p, v in items:
            if p not in by_pitch or v > by_pitch[p]:
                by_pitch[p] = v
        poly[t] = sum(
            1 for p, v in by_pitch.items()
            if not any((p - h) in by_pitch and v < _POLY_HARM_VEL_RATIO * by_pitch[p - h] for h in _POLY_HARMONICS)
        )
    return poly


def _merge_duplicate_notes(notes, max_gap_sec=0.03):
    """合併 L/R 雙聲道各自辨識出的重疊同音高音符，保留較高力度與較寬時長。"""
    merged = []
    for n in sorted(notes, key=lambda n: (n.pitch, n.start)):
        if merged and merged[-1].pitch == n.pitch and n.start <= merged[-1].end + max_gap_sec:
            merged[-1].end = max(merged[-1].end, n.end)
            merged[-1].velocity = max(merged[-1].velocity, n.velocity)
        else:
            merged.append(n)
    return merged

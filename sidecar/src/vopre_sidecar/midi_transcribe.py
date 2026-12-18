"""
人聲轉 MIDI 引擎（輸入都是「已補前置空白」的去混響人聲，時間軸與輸出分軌一致）：
- 主唱：70 Hz 高通 + 穩健音量正規化 -> GAME ONNX -> vocal_postproc 精煉
- 和聲：Basic Pitch 多音辨識 -> 過濾（無聲段、泛音假音、主唱漏音）
        -> 分段估計聲部數 -> 依音高順序拆成 1~4 軌
"""
import math
import os
import shutil
import tempfile
from functools import lru_cache
from itertools import combinations

import librosa
import numpy as np
import pretty_midi
import soundfile as sf
from basic_pitch.inference import predict as bp_predict
from scipy.signal import butter, sosfiltfilt

from .config import BP_MODEL_PATH, MODEL_DIR, clear_memory
from .device_utils import resolve_onnx_providers
from .game_engine import DEFAULT_GAME_MODEL_SIZE, GameExtractor, normalize_game_size
from .vocal_postproc import VocalNote, apply_quantization, note_in_intervals, refine_main_vocal_notes, scale_at_time

ANALYSIS_SR = 16000


# ===========================================================================
# 共用工具
# ===========================================================================
def _soft_limit(y, ceiling=0.95, knee=0.85):
    """
    只有峰值超過 ceiling 時才動作：把超過 knee 的部分用 tanh 平滑壓到 ceiling 以內，不硬切（硬切會產生假泛音）。
    上限留在 0.95 而不是 1.0，是因為之後降取樣到 16 kHz 時波形峰值會略為變高，仍需保持在 ±1 以內。
    """
    if float(np.max(np.abs(y))) <= ceiling:
        return y
    y = y.copy()
    over = np.abs(y) > knee
    headroom = ceiling - knee
    y[over] = np.sign(y[over]) * (knee + headroom * np.tanh((np.abs(y[over]) - knee) / headroom))
    return y


def preprocess_vocal_for_midi(wav_path, clean_wav_path, hpf_hz=70.0):
    """
    70 Hz 零相位高通（去掉低頻噴麥與嗡聲）+ 以 99.5 百分位為基準的音量正規化
    （不用最大值，避免一聲爆音把整首壓小）。回傳 False 代表整軌幾乎無聲。
    """
    y, sr = librosa.load(wav_path, sr=44100, mono=True)
    if len(y) == 0 or float(np.max(np.abs(y))) < 1e-6:
        sf.write(clean_wav_path, np.zeros(max(len(y), 1), dtype=np.float32), sr)
        return False

    if len(y) > 32:
        sos = butter(4, hpf_hz, btype="highpass", fs=sr, output="sos")
        y = sosfiltfilt(sos, y).astype(np.float32)

    ref_level = float(np.percentile(np.abs(y), 99.5)) or float(np.max(np.abs(y)))
    if ref_level < 1e-6:
        sf.write(clean_wav_path, np.zeros_like(y, dtype=np.float32), sr)
        return False

    y = _soft_limit(y * (0.78 / ref_level))
    sf.write(clean_wav_path, y.astype(np.float32), sr, subtype="FLOAT")
    return True


def get_active_backing_intervals(backing_wav_path, pad_sec=0.08):
    """以 RMS 能量找出真正有和聲的時間區段 [(起, 訖), ...]，過濾靜音底噪。"""
    y, sr = librosa.load(backing_wav_path, sr=22050, mono=True)
    if len(y) == 0 or float(np.max(np.abs(y))) < 1e-6:
        return []

    hop_len = 512
    rms = librosa.feature.rms(y=y, frame_length=2048, hop_length=hop_len)[0]
    peak_rms = float(np.percentile(rms, 98)) if len(rms) else 0.0
    if peak_rms < 1e-6:
        return []
    noise_floor = float(np.percentile(rms, 12))
    threshold = min(max(noise_floor * 2.5, peak_rms * 0.06, 0.0045), peak_rms * 0.35)

    dt = hop_len / sr
    intervals = []
    seg_start = None
    for idx, is_active in enumerate(np.append(rms > threshold, False)):  # 結尾補 False 收尾
        t = idx * dt
        if is_active and seg_start is None:
            seg_start = max(0.0, t - pad_sec)
        elif not is_active and seg_start is not None:
            seg_end = min(t, len(y) / sr) + pad_sec
            if intervals and (seg_start - intervals[-1][1]) < 0.16:
                intervals[-1] = (intervals[-1][0], seg_end)
            else:
                intervals.append((seg_start, seg_end))
            seg_start = None
    return intervals


def _segment_rms(y, sr, start_t, end_t):
    seg = y[max(0, int(start_t * sr)):max(int(end_t * sr), int(start_t * sr) + 1)]
    return float(np.sqrt(np.mean(seg ** 2))) if len(seg) else 0.0


def _write_midi(instruments, out_mid_path, midi_tempo, lyrics=None):
    pm = pretty_midi.PrettyMIDI(initial_tempo=float(midi_tempo))
    pm.instruments.extend(instruments)
    pm.write(out_mid_path)
    if lyrics:
        import mido

        mid = mido.MidiFile(out_mid_path, charset="utf8")
        tr_idx = 1 if len(mid.tracks) > 1 else 0
        track = mid.tracks[tr_idx]
        tempo_us = mido.bpm2tempo(float(midi_tempo))
        abs_msgs = []
        abs_t = 0
        for msg in track:
            abs_t += msg.time
            if msg.type != "end_of_track":
                abs_msgs.append((abs_t, 1, msg))
        for t_sec, text in lyrics:
            if text:
                tick = max(0, int(mido.second2tick(float(t_sec), mid.ticks_per_beat, tempo_us)))
                abs_msgs.append((tick, 0, mido.MetaMessage("lyrics", text=str(text), time=0)))
        abs_msgs.sort(key=lambda item: (item[0], item[1]))
        new_tr = mido.MidiTrack()
        last_t = 0
        for t_val, _, msg in abs_msgs:
            new_tr.append(msg.copy(time=max(0, t_val - last_t)))
            last_t = t_val
        new_tr.append(mido.MetaMessage("end_of_track", time=0))
        mid.tracks[tr_idx] = new_tr
        mid.save(out_mid_path)


# ===========================================================================
# 主唱
# ===========================================================================
@lru_cache(maxsize=2)
def _get_game_extractor(model_size=DEFAULT_GAME_MODEL_SIZE, use_gpu=True):
    return GameExtractor(MODEL_DIR, use_gpu=use_gpu, model_size=model_size)


SILENT_NOTE_RATIO = 0.01  # 比整首大聲處小 40 dB 以上視為沒在唱


def transcribe_main_vocal(
    audio_path,
    out_mid_path,
    midi_tempo,
    backing_audio_path=None,
    use_gpu=True,
    scale_pitch_classes=None,
    scale_segments=None,
    quantize_strength=0.0,
    quantize_mode="smart",
    game_model_size=DEFAULT_GAME_MODEL_SIZE,
    return_f0_curve=False,
    lyric_options=None,
    step=None,
):
    """
    主唱轉譜：前處理 -> GAME -> vocal_postproc 精煉 ->（選配歌詞對齊與切分）-> 輸出 MIDI。
    回傳「疑似混入和聲」的時間區段清單；return_f0_curve=True 時回傳 (清單, f0 曲線)。
    step：progress.StepProgress 或 None。前處理後到 5%，載入 GAME 模型後到 20%，
    逐段推論佔 20%~90%，精煉與輸出之後補滿。
    """
    game_step = step.sub(0.20, 0.90) if step is not None else None
    work_dir = tempfile.mkdtemp()
    overlap_warnings = []
    f0_curve = None
    try:
        cleaned_wav = os.path.join(work_dir, "main_clean.wav")
        notes = []
        if preprocess_vocal_for_midi(audio_path, cleaned_wav):
            if step is not None:
                step(0.05)
            size_key = normalize_game_size(game_model_size)
            extractor = _get_game_extractor(model_size=size_key, use_gpu=use_gpu)
            if game_step is not None:
                game_step(0.0)
            notes = extractor.extract(cleaned_wav, on_progress=game_step)
            backing_intervals = None
            if backing_audio_path and os.path.exists(backing_audio_path):
                backing_intervals = get_active_backing_intervals(backing_audio_path, pad_sec=0.06)
            # 若啟用歌詞對齊，先以未量化音符對齊音節並切分同音連唱，再統一進行節奏量化
            use_lyrics = bool(lyric_options and getattr(lyric_options, "enabled", False))
            notes, overlap_warnings, f0_curve = refine_main_vocal_notes(
                notes,
                cleaned_wav,
                backing_active_intervals=backing_intervals,
                use_gpu=use_gpu,
                scale_pitch_classes=scale_pitch_classes,
                scale_segments=scale_segments,
                bpm=midi_tempo,
                quantize_strength=0.0 if use_lyrics else quantize_strength,
                quantize_mode=quantize_mode,
                return_f0_curve=True,
            )

        vocal_inst = pretty_midi.Instrument(program=0, name="Main_Vocal")
        midi_lyrics = []
        if notes:
            # 力度：依每顆音的實際音量，對應到 48~124
            y, sr = librosa.load(cleaned_wav, sr=ANALYSIS_SR, mono=True)
            levels = [_segment_rms(y, sr, s, e) for s, e, _ in notes]
            loud_ref = max(float(np.percentile(levels, 98)), 1e-4)
            v_notes = []
            for (start_t, end_t, pitch), level in zip(notes, levels):
                if level < loud_ref * SILENT_NOTE_RATIO:  # 轉譜模型偶爾在靜音處生出假音
                    continue
                rel = float(np.clip(level / loud_ref, 0.0, 1.0))
                vel = int(np.clip(round(48.0 + (rel ** 0.65) * 76.0), 48, 124))
                v_notes.append(VocalNote(start=start_t, end=end_t, pitch=int(np.clip(round(pitch), 21, 108)), velocity=vel))

            if v_notes and lyric_options and getattr(lyric_options, "enabled", False):
                from .lyric_pipeline import align_and_map_lyrics

                v_notes, lyric_warnings = align_and_map_lyrics(
                    cleaned_wav, v_notes, lyric_options, MODEL_DIR, use_gpu=use_gpu,
                )
                overlap_warnings.extend(lyric_warnings)
                if quantize_strength and quantize_strength > 0 and midi_tempo and v_notes:
                    q_tuples = apply_quantization(
                        [(vn.start, vn.end, vn.pitch) for vn in v_notes],
                        bpm=midi_tempo,
                        quantize_strength=float(quantize_strength),
                        quantize_mode=quantize_mode,
                    )
                    v_notes = [
                        VocalNote(start=qs, end=qe, pitch=int(qp), velocity=vn.velocity, lyric=vn.lyric)
                        for vn, (qs, qe, qp) in zip(v_notes, q_tuples)
                    ]

            for vn in v_notes:
                vocal_inst.notes.append(pretty_midi.Note(
                    velocity=vn.velocity,
                    pitch=vn.pitch,
                    start=vn.start,
                    end=vn.end,
                ))
                if vn.lyric:
                    midi_lyrics.append((vn.start, vn.lyric))

        _write_midi([vocal_inst], out_mid_path, midi_tempo, lyrics=midi_lyrics)
        if step is not None:
            step(1.0)
        if return_f0_curve:
            return overlap_warnings, f0_curve
        return overlap_warnings
    finally:
        shutil.rmtree(work_dir, ignore_errors=True)
        clear_memory()


# ===========================================================================
# 和聲：音符過濾
# ===========================================================================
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
                if overlap >= 0.5 * (high.end - high.start) and high.velocity < 0.55 * low.velocity:
                    ghosts.add(high_idx)
                elif diff == 12 and overlap >= 0.6 * (low.end - low.start) and low.velocity < 0.45 * high.velocity:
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
            if overlap >= 0.5 * weak_dur and (
                weak.velocity < 0.72 * strong.velocity
                or (weak_dur < 0.18 and weak.velocity < 0.85 * strong.velocity)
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
    weak_vel = max(52.0, 0.60 * median_vel)
    very_weak_vel = max(46.0, 0.48 * median_vel)
    kept = []
    for n in notes:
        dur = n.end - n.start
        scale_set = scale_at_time(0.5 * (n.start + n.end), scale_pitch_classes, scale_segments)
        if scale_set and (n.pitch % 12) not in scale_set and (
            (n.velocity < weak_vel and dur < 0.25)
            or (n.velocity < very_weak_vel and dur < 0.45)
        ):
            continue
        kept.append(n)
    return kept


# 實測：移除疑似主唱漏音會連真正的和聲一起刪掉（LET ME BATTLE 召回 19→26 %），預設關閉
REMOVE_MAIN_BLEED = False


def _remove_main_vocal_bleed(notes, main_notes, backing_wav, main_wav):
    """
    剔除主唱漏音：
    - 與主唱同時、同音高且和聲軌能量 < 主唱 0.35 倍 → 主唱漏音
    - 與主唱同時、差 1 半音（滑音／抖音漏音）、短於 0.35s 且和聲軌能量 < 主唱 0.22 倍 → 主唱漏音
    夠大聲的同音（真的有人在疊唱）會保留。
    """
    if not main_notes or not os.path.exists(main_wav):
        return notes
    y_b, _ = librosa.load(backing_wav, sr=ANALYSIS_SR, mono=True)
    y_m, _ = librosa.load(main_wav, sr=ANALYSIS_SR, mono=True)

    kept = []
    for n in notes:
        dur = n.end - n.start
        is_bleed = False
        for m in main_notes:
            if m.start >= n.end:
                break
            pitch_diff = abs(m.pitch - n.pitch)
            if pitch_diff > 1:
                continue
            overlap = min(n.end, m.end) - max(n.start, m.start)
            if pitch_diff == 0 and overlap >= 0.7 * dur:
                s, e = max(n.start, m.start), min(n.end, m.end)
                if _segment_rms(y_b, ANALYSIS_SR, s, e) < 0.35 * _segment_rms(y_m, ANALYSIS_SR, s, e):
                    is_bleed = True
                    break
            elif pitch_diff == 1 and dur < 0.35 and overlap >= 0.75 * dur:
                s, e = max(n.start, m.start), min(n.end, m.end)
                if _segment_rms(y_b, ANALYSIS_SR, s, e) < 0.22 * _segment_rms(y_m, ANALYSIS_SR, s, e):
                    is_bleed = True
                    break
        if not is_bleed:
            kept.append(n)
    return kept


# ===========================================================================
# 和聲：聲部數估計
# ===========================================================================
def _stereo_width(wav_path, spans):
    """
    人聲頻段（150 Hz~4 kHz）的 Side/Mid 能量比，只計算 spans 時間範圍內。
    值越大代表左右差異越大；單聲道或無資料回傳 None。
    """
    if not wav_path or not os.path.exists(wav_path) or not spans:
        return None
    y, sr = sf.read(wav_path, dtype="float32", always_2d=True)
    if y.shape[1] < 2:
        return None
    mask = np.zeros(len(y), dtype=bool)
    for s, e in spans:
        mask[max(0, int(s * sr)):min(len(y), int(e * sr))] = True
    if not np.any(mask):
        return None
    sos = butter(4, [150.0, 4000.0], btype="bandpass", fs=sr, output="sos")
    mid = sosfiltfilt(sos, 0.5 * (y[:, 0] + y[:, 1]))[mask]
    side = sosfiltfilt(sos, 0.5 * (y[:, 0] - y[:, 1]))[mask]
    mid_energy = float(np.mean(mid ** 2))
    if mid_energy < 1e-10:
        return None
    return float(np.sqrt(np.mean(side ** 2) / mid_energy))


def _backing_is_wider_than_main(backing_wav, backing_notes, main_wav, main_notes):
    """
    和聲是否有明顯的左右分軌。以主唱當基準：殘響會讓兩軌同時變寬，
    只有和聲明顯比主唱寬，才算真的有 L/R 分開錄的和聲。
    """
    backing_width = _stereo_width(backing_wav, [(n.start, n.end) for n in backing_notes])
    if backing_width is None:
        return False
    main_width = _stereo_width(main_wav, [(n.start, n.end) for n in (main_notes or [])])
    if main_width is None:
        return backing_width >= 0.35
    return backing_width >= max(0.30, main_width + 0.15)


def _merge_into_sections(intervals, max_gap_sec=1.0):
    sections = []
    for s, e in intervals:
        if sections and s - sections[-1][1] < max_gap_sec:
            sections[-1] = (sections[-1][0], e)
        else:
            sections.append((s, e))
    return sections


_POLY_HARMONICS = (12, 19, 24, 28, 31, 36)  # 估聲部數時排除的上方泛音半音差
_POLY_HARM_VEL_RATIO = 0.60                  # 泛音力度低於基音此比例才不計入獨立聲部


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


def estimate_backing_voice_count(notes, sections, stereo_wide=False):
    """
    估計和聲聲部數 (1~4)：
    1. 以乾淨同時發聲數計算（修剪音尾拖尾、排除上方弱泛音，避免單／雙聲部被誤膨脹）
    2. 依聲部數遞減門檻（2/3/4 部同時被 Basic Pitch 抓到的機率隨遮蔽指數下降，
       全曲門檻依序為 10% / 2.5% / 0.8%，最短累計 0.6 / 0.4 / 0.25 秒）
    3. 局部 12 秒滑動視窗（步進 2 秒）：門檻 20% / 12% / 5%、累計 1.2 / 0.8 / 0.4 秒，
       讓只有副歌才出現的多部和聲不會被整首長段落稀釋
    4. 判斷為 1 部、但和聲明顯比主唱寬且有少量雙音時，升為 2 部
    """
    if not notes:
        return 0
    dt = 0.02
    poly = _clean_polyphony_grid(notes, dt=dt, tail_trim=0.10)
    all_active = poly[poly > 0]
    if len(all_active) == 0:
        return 1

    def level_for(active, ratios, min_secs):
        level = 1
        n_act = len(active)
        for k, min_r, min_s in zip((2, 3, 4), ratios, min_secs):
            k_frames = int(np.sum(active >= k))
            if k_frames / n_act >= min_r and k_frames * dt >= min_s:
                level = k
        return level

    estimate = level_for(all_active, (0.10, 0.025, 0.008), (0.60, 0.40, 0.25))

    win = int(round(12.0 / dt))
    step = int(round(2.0 / dt))
    for i in range(0, max(1, len(poly) - win + 1), step):
        seg = poly[i:i + win]
        seg_active = seg[seg > 0]
        if len(seg_active) * dt >= 3.0:
            estimate = max(estimate, level_for(seg_active, (0.20, 0.12, 0.05), (1.20, 0.80, 0.40)))

    if (
        estimate == 1
        and stereo_wide
        and float(np.mean(all_active >= 2)) >= 0.05
        and int(np.sum(all_active >= 2)) * dt >= 0.5
    ):
        estimate = 2
    return estimate


def estimate_section_voice_counts(notes, sections, max_voices):
    """
    逐段估聲部數，回傳 [(起, 迄, 聲部數)]。長段落切成約 4 秒一塊（切在音與音之間），
    使用乾淨同時發聲數與隨聲部數遞減的門檻（2/3/4 部：10%/4%/1.5%，最短 0.25/0.16/0.08 秒）；
    相鄰同數量的塊合併。
    """
    dt = 0.02
    ordered = sorted(notes, key=lambda n: n.start)
    poly_full = _clean_polyphony_grid(ordered, dt=dt, tail_trim=0.06)
    chunks = []
    for s, e in sections:
        start, reach = s, s
        for n in ordered:
            if n.start < s or n.start >= e:
                continue
            if n.start - start >= 4.0 and n.start >= reach - 0.1:
                chunks.append((start, n.start))
                start = n.start
            reach = max(reach, n.end)
        chunks.append((start, max(e, reach)))

    ratios = {2: 0.10, 3: 0.04, 4: 0.015}
    min_secs = {2: 0.25, 3: 0.16, 4: 0.08}
    counts = []
    for s, e in chunks:
        a = max(0, int(s / dt))
        b = min(len(poly_full), max(a + 1, int(np.ceil(e / dt))))
        seg = poly_full[a:b]
        active = seg[seg > 0]
        level = 1
        if len(active):
            for k in range(2, max_voices + 1):
                frames = int(np.sum(active >= k))
                if frames / len(active) >= ratios[k] and frames * dt >= min_secs[k]:
                    level = k
        if counts and counts[-1][2] == level and s - counts[-1][1] < 1.0:
            counts[-1] = (counts[-1][0], e, level)
        else:
            counts.append((s, e, level))
    return counts


# ===========================================================================
# 和聲：拆成多個聲部
# ===========================================================================
ONSET_GROUP_SEC = 0.04      # 起音相差這麼近的音視為同時開始
LEGATO_OVERLAP_SEC = 0.12   # 前一顆音的尾巴與新音重疊不到這麼久，視為連音換字（修剪尾巴即可）
CROSSING_PENALTY = 14.0     # 聲部交錯（上面的聲部唱得比下面低）的額外成本
EMPTY_VOICE_PENALTY = 7.5   # 啟用全新空軌的門檻（避免單旋律因空軌 cost=0 被亂灑到多軌）
STALE_VOICE_PENALTY = 4.5   # 久未發聲軌道的切換懲罰（單聲部優先續留在剛唱過的同一軌）
DECAY_TAU_SEC = 1.8         # 音高記憶時間衰減常數（秒）：太久以前的舊音符不再亂吸新段落
ANCHOR_WEIGHT = 0.45        # 自然音域中心（高／中／低）拉力權重
PAN_WEIGHT = 5.0            # 左右聲道擺位連續性權重（立體聲分軌和聲時生效）


def _compute_note_pans(wav_path, notes):
    """計算每顆音符在人聲頻段（150 Hz~4 kHz）的左右聲道擺位 pan ∈ [-1, +1]（-1=左, +1=右）。"""
    if not wav_path or not os.path.exists(wav_path) or not notes:
        return None
    y, sr = sf.read(wav_path, dtype="float32", always_2d=True)
    if y.shape[1] < 2 or len(y) < 32:
        return None
    sos = butter(4, [150.0, 4000.0], btype="bandpass", fs=sr, output="sos")
    left = sosfiltfilt(sos, y[:, 0])
    right = sosfiltfilt(sos, y[:, 1])
    pans = {}
    n_len = len(left)
    for n in notes:
        s = max(0, int(n.start * sr))
        e = min(n_len, max(s + 1, int(n.end * sr)))
        el = float(np.mean(left[s:e] ** 2))
        er = float(np.mean(right[s:e] ** 2))
        denom = el + er
        if denom > 1e-12:
            pans[id(n)] = (er - el) / denom
    return pans


def _compute_register_anchors(notes, num_voices):
    """依全曲和聲音高分布建立由高到低的自然音域中心（Voice_1 最高、Voice_N 最低）。"""
    pitches = np.array([n.pitch for n in notes], dtype=float)
    if len(pitches) == 0:
        return [60.0] * num_voices
    if num_voices == 1:
        return [float(np.median(pitches))]
    quantiles = np.linspace(82.0, 18.0, num_voices)
    return [float(np.percentile(pitches, q)) for q in quantiles]


def _group_by_onset(notes):
    groups = []
    for n in sorted(notes, key=lambda n: n.start):
        if groups and n.start - groups[-1][0].start <= ONSET_GROUP_SEC:
            groups[-1].append(n)
        else:
            groups.append([n])
    return groups


def _is_sounding(voice_notes, at_time):
    return bool(voice_notes) and voice_notes[-1].end > at_time + LEGATO_OVERLAP_SEC


BEAM_WIDTH = 200            # 同時保留幾種分法
LANE_CONTEXT_NOTES = 24     # 判斷聲部音域時參考齊唱段落最近的幾顆音
KEEP_ALL_NOTES = True       # 段落聲部不夠時借用其他空聲部，不丟音
DROPPED_NOTE_PENALTY = 30.0  # 沒地方放而丟掉一個音的成本


def _assignment_cost(voice_ids, group, voices, start, anchors, voice_pan, note_pans, use_pan):
    """
    把 group（已依音高由高到低排序）依序放進 voice_ids 的綜合成本：
    - 近期音高連續性（隨靜音時間指數衰減，太久之前的音不再亂吸）
    - 空軌啟動成本＋自然音域錨點（防止單聲部被免費空軌切碎亂跳）
    - 左右聲道擺位連續性（立體聲和聲優先維持同側聲道）
    - 聲部交錯懲罰
    """
    cost = 0.0
    for v, note in zip(voice_ids, group):
        if voices[v]:
            prev = voices[v][-1]
            gap = max(0.0, note.start - prev.end)
            w = math.exp(-gap / DECAY_TAU_SEC)
            cost += w * abs(prev.pitch - note.pitch) + (1.0 - w) * (
                STALE_VOICE_PENALTY + ANCHOR_WEIGHT * abs(anchors[v] - note.pitch)
            )
            if use_pan and note_pans is not None and voice_pan[v] is not None:
                n_pan = note_pans.get(id(note))
                if n_pan is not None:
                    cost += PAN_WEIGHT * math.exp(-gap / 4.0) * abs(voice_pan[v] - n_pan)
        else:
            cost += EMPTY_VOICE_PENALTY + ANCHOR_WEIGHT * abs(anchors[v] - note.pitch) + 0.25 * v

        for u, other in enumerate(voices):
            if u == v or u in voice_ids or not _is_sounding(other, start):
                continue
            q = other[-1].pitch
            if (u < v and q < note.pitch) or (u > v and q > note.pitch):
                cost += CROSSING_PENALTY
    return cost


def _choose_lanes(section_notes, k, voices, anchors, full_notes=None):
    """
    這一段只有 k 部：挑 k 個音域最接得上的聲部（保持高到低的順序）。
    音域以時間上最近的「全部聲部齊唱」段落（前後都看）為準；沒有的話看各聲部上一顆音。
    """
    pitches = np.array([n.pitch for n in section_notes], dtype=float)
    targets = [np.percentile(pitches, q) for q in (np.linspace(82.0, 18.0, k) if k > 1 else [50.0])]
    home = [voices[v][-1].pitch if voices[v] else anchors[v] for v in range(len(voices))]
    if full_notes:
        now = float(np.mean([n.start for n in section_notes]))
        for v, lane in enumerate(full_notes):
            near = sorted(lane, key=lambda n: abs(n.start - now))[:LANE_CONTEXT_NOTES]
            if near:
                home[v] = float(np.median([n.pitch for n in near]))
    return min(
        combinations(range(len(voices)), k),
        key=lambda vs: sum(abs(home[v] - t) + 0.01 * v for v, t in zip(vs, targets)),
    )


def assign_notes_to_voices(notes, num_voices, note_pans=None, use_pan=False, section_counts=None):
    """
    有部數較少的段落時分兩輪：第一輪分完，記下各聲部在齊唱段落的音域；第二輪照那個音域決定
    少部段落該放哪幾軌。分配規則見 _search_voices。
    """
    full_notes = None
    full = [(s, e) for s, e, k in section_counts or [] if k >= num_voices]
    if full and len(full) < len(section_counts):
        copies = [pretty_midi.Note(n.velocity, n.pitch, n.start, n.end) for n in notes]
        pans = None if note_pans is None else {id(c): note_pans.get(id(n)) for c, n in zip(copies, notes)}
        first = _search_voices(copies, num_voices, pans, use_pan, section_counts)
        full_notes = [[n for n in lane if any(s <= n.start < e for s, e in full)] for lane in first]
    return _search_voices(notes, num_voices, note_pans, use_pan, section_counts, full_notes)


def _search_voices(notes, num_voices, note_pans, use_pan, section_counts, full_notes=None):
    """
    把音符分配到各聲部，Voice_1 固定是最高聲部、Voice_2 次高……
    不是一個音定一個音：同時保留多種分法往後算（束搜尋），整體成本最低的那條才算數。
    - 同時起音的一組音，依音高由高到低放進「空著的聲部」（保持上下順序）
    - 成本看音高跳動、擺位連貫、交錯；空的聲部不夠時丟掉最弱最短的音，不截斷正在唱的音
    - 有給 section_counts 時，只有 k 部的段落只用其中 k 個聲部，其餘留白
    """
    voices = [[] for _ in range(num_voices)]
    if not notes or num_voices <= 0:
        return voices
    anchors = _compute_register_anchors(notes, num_voices)
    pending = list(section_counts or [])
    # 一種分法：(累計成本, 各聲部最後一顆音, 各聲部擺位, 目前可用聲部, 已放音符的鏈結串列)
    beam = [(0.0, [[] for _ in range(num_voices)], [None] * num_voices, range(num_voices), None)]

    for group in _group_by_onset(notes):
        start = group[0].start
        while pending and start >= pending[0][0] - ONSET_GROUP_SEC:
            s, e, k = pending.pop(0)
            inside = [n for n in notes if s - ONSET_GROUP_SEC <= n.start < e]
            if inside:
                beam = [(c, tails, pan, _choose_lanes(inside, min(k, num_voices), tails, anchors, full_notes), path)
                        for c, tails, pan, _, path in beam]
        strongest = sorted(group, key=lambda n: n.velocity * (n.end - n.start), reverse=True)
        candidates = {}
        for cost, tails, pan, lanes, path in beam:
            free = [v for v in lanes if not _is_sounding(tails[v], start)]
            if KEEP_ALL_NOTES and len(free) < len(group):
                # 段落的聲部數估少了：借用其他空著的聲部，而不是把音丟掉
                free += [v for v in range(num_voices) if v not in lanes and not _is_sounding(tails[v], start)]
                free.sort()
            chosen = sorted(strongest[:len(free)], key=lambda n: -n.pitch)
            cost += DROPPED_NOTE_PENALTY * (len(group) - len(chosen))
            for vs in combinations(free, len(chosen)):
                total = cost + _assignment_cost(vs, chosen, tails, start, anchors, pan, note_pans, use_pan)
                new_tails, new_pan, new_path = list(tails), list(pan), path
                for v, note in zip(vs, chosen):
                    new_tails[v] = [note]
                    new_path = (v, note, new_path)
                    n_pan = None if note_pans is None else note_pans.get(id(note))
                    if n_pan is not None:
                        new_pan[v] = n_pan if new_pan[v] is None else (0.35 * n_pan + 0.65 * new_pan[v])
                key = (tuple(id(x[0]) if x else 0 for x in new_tails), tuple(lanes))
                if key not in candidates or total < candidates[key][0]:
                    candidates[key] = (total, new_tails, new_pan, lanes, new_path)
        beam = sorted(candidates.values(), key=lambda h: h[0])[:BEAM_WIDTH]

    path, placed = beam[0][4], []
    while path:
        placed.append(path[:2])
        path = path[2]
    for v, note in reversed(placed):
        if voices[v] and voices[v][-1].end > note.start:  # 連音換字：修掉前一顆的尾巴
            voices[v][-1].end = max(voices[v][-1].start + 0.03, note.start)
        voices[v].append(note)
    return voices


# ===========================================================================
# 和聲：主流程
# ===========================================================================
BP_BACKING_ONSET_THRESHOLD = 0.38
BP_BACKING_FRAME_THRESHOLD = 0.25
STEREO_SPLIT_MIN_WIDTH = 0.15  # Side/Mid >= 此值才把 L/R 分開辨識，純雙單聲道只跑一次


_BP_MODEL_CACHE = {}


def _get_basic_pitch_model(use_gpu=True):
    """建立並快取 Basic Pitch ONNX Model，依裝置自動套用 CUDA / DirectML / CPU Provider。"""
    import onnxruntime as ort
    from basic_pitch.inference import Model as BasicPitchModel

    providers = resolve_onnx_providers(use_gpu=use_gpu)
    key = tuple(
        (p[0], tuple(sorted(p[1].items()))) if isinstance(p, tuple) else str(p)
        for p in providers
    )
    cached = _BP_MODEL_CACHE.get(key)
    if cached is not None:
        return cached

    model_path = str(BP_MODEL_PATH)
    if model_path.endswith(".onnx") and os.path.isfile(model_path):
        sess_opts = ort.SessionOptions()
        sess_opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
        sess_opts.enable_mem_pattern = False
        sess_opts.enable_cpu_mem_arena = False
        bp_model = BasicPitchModel.__new__(BasicPitchModel)
        bp_model.model_type = BasicPitchModel.MODEL_TYPES.ONNX
        bp_model.model = ort.InferenceSession(model_path, sess_options=sess_opts, providers=providers)
    else:
        bp_model = BasicPitchModel(model_path)
    _BP_MODEL_CACHE[key] = bp_model
    return bp_model


def _run_basic_pitch_notes(cleaned_wav, active_intervals, midi_tempo, min_duration_sec, use_gpu=True):
    _, _, note_events = bp_predict(
        cleaned_wav,
        model_or_model_path=_get_basic_pitch_model(use_gpu=use_gpu),
        onset_threshold=BP_BACKING_ONSET_THRESHOLD,
        frame_threshold=BP_BACKING_FRAME_THRESHOLD,
        minimum_note_length=max(min_duration_sec * 1000.0, 40.0),
        minimum_frequency=65.0,
        maximum_frequency=1400.0,
        melodia_trick=True,
        midi_tempo=midi_tempo,
    )
    notes = []
    for start_t, end_t, pitch, amplitude, *_ in note_events:
        start_t, end_t = float(start_t), float(end_t)
        if end_t - start_t < min_duration_sec:
            continue
        if not note_in_intervals(start_t, end_t, active_intervals):
            continue
        notes.append(pretty_midi.Note(
            velocity=int(np.clip(round(float(amplitude) * 127.0), 35, 127)),
            pitch=int(np.clip(int(pitch), 21, 108)),
            start=start_t,
            end=end_t,
        ))
    return notes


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


def transcribe_backing_vocal(
    audio_path,
    out_mid_path,
    midi_tempo,
    backing_voices=1,
    auto_voices=True,
    main_audio_path=None,
    main_mid_path=None,
    min_duration_sec=0.07,
    scale_pitch_classes=None,
    scale_segments=None,
    quantize_strength=0.0,
    quantize_mode="smart",
    use_gpu=True,
):
    """和聲多聲部轉譜，回傳實際輸出的聲部數（0 = 關閉或無和聲）。"""
    work_dir = tempfile.mkdtemp()
    try:
        cleaned_wav = os.path.join(work_dir, "backing_clean.wav")
        if not auto_voices and int(backing_voices) == 0:
            _write_midi([pretty_midi.Instrument(program=0, name="Backing_Muted")], out_mid_path, midi_tempo)
            return 0
        if not preprocess_vocal_for_midi(audio_path, cleaned_wav):
            _write_midi([], out_mid_path, midi_tempo)
            return 0

        # 1. Basic Pitch 多音辨識（有明顯左右分軌的和聲改為 L/R 分開辨識再合併，避免互相遮蓋）
        active_intervals = get_active_backing_intervals(cleaned_wav, pad_sec=0.08)
        stereo_width = _stereo_width(audio_path, active_intervals)
        use_stereo = stereo_width is not None and stereo_width >= STEREO_SPLIT_MIN_WIDTH
        if use_stereo:
            y_st, sr_st = sf.read(audio_path, dtype="float32", always_2d=True)
            notes = []
            for ch in (0, 1):
                ch_raw = os.path.join(work_dir, f"backing_ch{ch}.wav")
                ch_clean = os.path.join(work_dir, f"backing_ch{ch}_clean.wav")
                sf.write(ch_raw, y_st[:, ch], sr_st, subtype="FLOAT")
                if preprocess_vocal_for_midi(ch_raw, ch_clean):
                    notes.extend(_run_basic_pitch_notes(ch_clean, active_intervals, midi_tempo, min_duration_sec, use_gpu=use_gpu))
            notes = _merge_duplicate_notes(notes)
        else:
            notes = _run_basic_pitch_notes(cleaned_wav, active_intervals, midi_tempo, min_duration_sec, use_gpu=use_gpu)

        # 2. 過濾：泛音／次諧波假音、±1 半音抖音殘影、主唱漏音、調外極弱雜音
        notes = _filter_harmonic_ghosts(notes)
        notes = _filter_semitone_clashes(notes)

        main_notes = []
        if main_mid_path and os.path.exists(main_mid_path):
            main_notes = sorted(
                (n for inst in pretty_midi.PrettyMIDI(main_mid_path).instruments for n in inst.notes),
                key=lambda n: n.start,
            )
        if main_audio_path and REMOVE_MAIN_BLEED:
            notes = _remove_main_vocal_bleed(notes, main_notes, audio_path, main_audio_path)
        if scale_pitch_classes or scale_segments:
            notes = _filter_out_of_scale_weak_notes(notes, scale_pitch_classes, scale_segments=scale_segments)

        # 3. 決定聲部數
        stereo_wide = _backing_is_wider_than_main(audio_path, notes, main_audio_path, main_notes)
        if auto_voices:
            num_voices = estimate_backing_voice_count(notes, _merge_into_sections(active_intervals), stereo_wide)
        else:
            num_voices = int(np.clip(int(backing_voices), 0, 4))
        if num_voices == 0:
            _write_midi([], out_mid_path, midi_tempo)
            return 0

        # 4. 拆軌輸出（立體聲和聲一併納入 L/R 擺位連續性）
        note_pans = _compute_note_pans(audio_path, notes) if (use_stereo and num_voices > 1) else None
        # 自動模式下各段聲部數不同：兩部的段落不硬拆成全曲最多的四部
        section_counts = (
            estimate_section_voice_counts(notes, _merge_into_sections(active_intervals), num_voices)
            if auto_voices and num_voices > 1 else None
        )
        tracks = []
        for idx, voice_notes in enumerate(
            assign_notes_to_voices(notes, num_voices, note_pans=note_pans, use_pan=bool(stereo_wide or use_stereo),
                                   section_counts=section_counts)
        ):
            ordered_voice = sorted(voice_notes, key=lambda n: n.start)
            if quantize_strength and quantize_strength > 0 and midi_tempo and ordered_voice:
                q_tuples = apply_quantization(
                    [(n.start, n.end, n.pitch) for n in ordered_voice],
                    bpm=midi_tempo,
                    quantize_strength=float(quantize_strength),
                    quantize_mode=quantize_mode,
                )
                ordered_voice = [
                    pretty_midi.Note(velocity=n.velocity, pitch=int(p), start=s, end=e)
                    for n, (s, e, p) in zip(ordered_voice, q_tuples)
                ]
            track = pretty_midi.Instrument(program=0, name=f"Backing_Voice_{idx + 1}")
            track.notes = ordered_voice
            tracks.append(track)
        _write_midi(tracks, out_mid_path, midi_tempo)
        return num_voices
    finally:
        shutil.rmtree(work_dir, ignore_errors=True)
        clear_memory()

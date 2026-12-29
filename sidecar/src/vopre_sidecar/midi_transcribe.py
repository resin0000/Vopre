"""
人聲轉 MIDI 引擎（輸入都是「已補前置空白」的去混響人聲，時間軸與輸出分軌一致）：
- 主唱：70 Hz 高通 + 穩健音量正規化 -> GAME ONNX -> vocal_postproc 精煉
- 和聲：Dettato 多音辨識（骨架）-> 過濾（無聲段、泛音假音、主唱漏音）
        -> 分段估計聲部數 -> 依音高順序拆成 1~4 軌 -> Basic Pitch 獨有且通過把關的音補進聲部
        （config.BACKING_ENGINE = "basic_pitch" 時退回只用 Basic Pitch 的舊流程）
"""
import logging
import os
import shutil
import tempfile
from functools import lru_cache

import librosa
import numpy as np
import pretty_midi
import soundfile as sf
from basic_pitch.inference import predict as bp_predict
from scipy.signal import butter, sosfiltfilt

from . import backing_dettato
from .backing_filter import (
    REMOVE_MAIN_BLEED,
    _backing_is_wider_than_main,
    _bandpass_stereo_lr,
    _bleed_cqt_pair,
    _filter_harmonic_ghosts,
    _filter_out_of_scale_weak_notes,
    _filter_semitone_clashes,
    _merge_duplicate_notes,
    _merge_into_sections,
    _remove_main_vocal_bleed,
    _segment_rms,
    _stereo_width,
)
from .config import BACKING_ENGINE, BP_MODEL_PATH, MODEL_DIR, clear_memory
from .device_utils import resolve_onnx_providers
from .game_engine import DEFAULT_GAME_MODEL_SIZE, GameExtractor, normalize_game_size, release_game_sessions
from .vocal_postproc import VocalNote, apply_quantization, note_in_intervals, refine_main_vocal_notes, release_f0_models
from .voice_assign import (
    _compute_note_pans,
    assign_notes_to_voices,
    estimate_backing_voice_count,
    estimate_section_voice_counts,
)

ANALYSIS_SR = 16000
logger = logging.getLogger(__name__)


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


# 和聲軌比主唱小超過這個值，就只剩分離模型漏出的主唱殘響（實測沒和聲的歌差 43 dB，有和聲的差 3~5 dB）
BACKING_RESIDUE_GAP_DB = 30.0


def _loud_level_db(wav_path):
    """整軌大聲處的音量：每 0.1 秒取 RMS，再取第 98 百分位（dBFS）。"""
    y, sr = sf.read(wav_path, dtype="float32", always_2d=True)
    y = y.mean(axis=1)
    win = max(sr // 10, 1)
    frames = y[: len(y) // win * win].reshape(-1, win)
    if not len(frames):
        return -240.0
    rms = float(np.percentile(np.sqrt((frames**2).mean(axis=1)), 98))
    return 20.0 * float(np.log10(max(rms, 1e-12)))


def backing_is_residue(backing_wav_path, main_wav_path):
    """前處理會把音量拉到固定大小，殘響因此被當成和聲、轉出一堆主唱的音；要在那之前擋掉。"""
    return _loud_level_db(main_wav_path) - _loud_level_db(backing_wav_path) > BACKING_RESIDUE_GAP_DB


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
    quantize_grid_div=4,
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
                quantize_grid_div=quantize_grid_div,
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
                        grid_div=quantize_grid_div,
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
        backing_dettato.release_models()
        _release_basic_pitch_models(keep_dml=True)
        clear_memory()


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


def _release_basic_pitch_models(keep_dml=True):
    for key in list(_BP_MODEL_CACHE):
        if keep_dml and any(p[0] == "DmlExecutionProvider" for p in key):
            continue
        _BP_MODEL_CACHE.pop(key, None)


def release_main_vocal_models():
    """在進入和聲轉譜前釋放主唱 GPU 模型與 CUDA 快取，避免與 Dettato / Basic Pitch 擠滿顯存。"""
    _get_game_extractor.cache_clear()
    release_game_sessions(keep_dml=True)
    release_f0_models()
    clear_memory()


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


def _is_ghost_candidate(cand, nearby):
    """補音候補是不是泛音／次諧波鬼音：和附近骨架音放在一起，被現成的鬼音過濾器刪掉就是。"""
    probe = pretty_midi.Note(max(35, min(127, cand.velocity)), cand.pitch, cand.start, cand.end)
    around = [pretty_midi.Note(m.velocity, m.pitch, m.start, m.end) for m in nearby]
    return not any(n is probe for n in _filter_harmonic_ghosts([*around, probe]))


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
    quantize_grid_div=4,
    use_gpu=True,
):
    """和聲多聲部轉譜，回傳實際輸出的聲部數（0 = 關閉或無和聲）。"""
    work_dir = tempfile.mkdtemp()
    try:
        cleaned_wav = os.path.join(work_dir, "backing_clean.wav")
        if not auto_voices and int(backing_voices) == 0:
            _write_midi([pretty_midi.Instrument(program=0, name="Backing_Muted")], out_mid_path, midi_tempo)
            return 0
        if main_audio_path and os.path.exists(main_audio_path) and backing_is_residue(audio_path, main_audio_path):
            logger.info("backing stem holds only residue of the lead; no harmony MIDI")
            _write_midi([], out_mid_path, midi_tempo)
            return 0
        if not preprocess_vocal_for_midi(audio_path, cleaned_wav):
            _write_midi([], out_mid_path, midi_tempo)
            return 0

        # 1. 多音辨識（有明顯左右分軌的和聲改為 L/R 分開辨識再合併，避免互相遮蓋）。
        #    先釋放主唱階段的 GPU 模型，確保和聲引擎有充裕顯存不會退回系統記憶體換頁。
        release_main_vocal_models()
        active_intervals = get_active_backing_intervals(cleaned_wav, pad_sec=0.08)
        backing_lr = _bandpass_stereo_lr(audio_path)
        stereo_width = _stereo_width(audio_path, active_intervals, filtered_lr=backing_lr)
        use_stereo = stereo_width is not None and stereo_width >= STEREO_SPLIT_MIN_WIDTH
        input_wavs = [cleaned_wav]
        if use_stereo:
            y_st, sr_st = sf.read(audio_path, dtype="float32", always_2d=True)
            input_wavs = []
            for ch in (0, 1):
                ch_raw = os.path.join(work_dir, f"backing_ch{ch}.wav")
                ch_clean = os.path.join(work_dir, f"backing_ch{ch}_clean.wav")
                sf.write(ch_raw, y_st[:, ch], sr_st, subtype="FLOAT")
                if preprocess_vocal_for_midi(ch_raw, ch_clean):
                    input_wavs.append(ch_clean)

        def detect_all(detect):
            notes = [n for wav in input_wavs for n in detect(wav)]
            return _merge_duplicate_notes(notes) if use_stereo else notes

        def basic_pitch(wav):
            return _run_basic_pitch_notes(wav, active_intervals, midi_tempo, min_duration_sec, use_gpu=use_gpu)

        use_dettato = BACKING_ENGINE == "dettato"
        bp_candidates = []
        if use_dettato:
            if not backing_dettato.is_installed(MODEL_DIR):
                raise RuntimeError("Dettato 權重未安裝（models 資料夾缺 dettato/）；請先下載模型，或設 VOPRE_BACKING_ENGINE=basic_pitch")
            notes = detect_all(
                lambda wav: backing_dettato.detect_notes(
                    wav, active_intervals, MODEL_DIR, use_gpu=use_gpu, min_duration_sec=min_duration_sec
                )
            )
            # Dettato 跑完立刻釋放 PyTorch VRAM，避免與 Basic Pitch ONNX CUDA 同時搶顯存
            backing_dettato.release_models()
            clear_memory()
            bp_candidates = _filter_semitone_clashes(_filter_harmonic_ghosts(detect_all(basic_pitch)))
            cqt_rel = backing_dettato._semitone_rel_cqt(cleaned_wav)
            bp_support = backing_dettato.note_support(cleaned_wav, bp_candidates, cqt_rel=cqt_rel)
            # Dettato 沒有力度：換成可信度排名並對齊 Basic Pitch 的分布，下面三個依力度判斷的濾波器才有作用
            backing_dettato.assign_velocities(
                notes, cleaned_wav, backing_dettato.reference_velocities(bp_candidates, bp_support), cqt_rel=cqt_rel
            )
        else:
            notes = detect_all(basic_pitch)

        # 2. 過濾：泛音／次諧波假音、±1 半音抖音殘影、主唱漏音、調外極弱雜音
        notes = _filter_harmonic_ghosts(notes)
        notes = _filter_semitone_clashes(notes)

        main_notes = []
        if main_mid_path and os.path.exists(main_mid_path):
            main_notes = sorted(
                (n for inst in pretty_midi.PrettyMIDI(main_mid_path).instruments for n in inst.notes),
                key=lambda n: n.start,
            )
        if main_audio_path and main_notes and REMOVE_MAIN_BLEED and os.path.exists(main_audio_path) and (notes or bp_candidates):
            bleed_cqt = _bleed_cqt_pair(audio_path, main_audio_path)
            notes = _remove_main_vocal_bleed(notes, main_notes, audio_path, main_audio_path, cqt_pair=bleed_cqt)
            if bp_candidates:
                kept_bp = _remove_main_vocal_bleed(
                    bp_candidates, main_notes, audio_path, main_audio_path, cqt_pair=bleed_cqt
                )
                kept_bp_ids = {id(c) for c in kept_bp}
                bp_support = [s for c, s in zip(bp_candidates, bp_support) if id(c) in kept_bp_ids]
                bp_candidates = kept_bp
        if scale_pitch_classes or scale_segments:
            notes = _filter_out_of_scale_weak_notes(notes, scale_pitch_classes, scale_segments=scale_segments)

        # 3. 決定聲部數
        stereo_wide = _backing_is_wider_than_main(
            audio_path, notes, main_audio_path, main_notes, filtered_lr=backing_lr
        )
        if auto_voices:
            num_voices = estimate_backing_voice_count(notes, _merge_into_sections(active_intervals), stereo_wide)
        else:
            num_voices = int(np.clip(int(backing_voices), 0, 4))
        if num_voices == 0:
            _write_midi([], out_mid_path, midi_tempo)
            return 0

        # 4. 拆軌輸出（立體聲和聲一併納入 L/R 擺位連續性）
        note_pans = (
            _compute_note_pans(audio_path, notes, filtered_lr=backing_lr)
            if (use_stereo and num_voices > 1) else None
        )
        # 自動模式下各段聲部數不同：兩部的段落不硬拆成全曲最多的四部
        section_counts = (
            estimate_section_voice_counts(notes, _merge_into_sections(active_intervals), num_voices)
            if auto_voices and num_voices > 1 else None
        )
        voices = assign_notes_to_voices(
            notes, num_voices, note_pans=note_pans, use_pan=bool(stereo_wide or use_stereo), section_counts=section_counts
        )
        if use_dettato and bp_candidates:
            # 骨架分好聲部後，Basic Pitch 獨有、音檔確有能量、放得進聲部的音才補進去（骨架的音不動）
            voices, fill_stats = backing_dettato.fill_in_voices(
                voices, bp_candidates, bp_support, _is_ghost_candidate
            )
            logger.info("backing fill-in: %s", fill_stats)
        tracks = []
        for idx, voice_notes in enumerate(voices):
            ordered_voice = sorted(voice_notes, key=lambda n: n.start)
            if quantize_strength and quantize_strength > 0 and midi_tempo and ordered_voice:
                q_tuples = apply_quantization(
                    [(n.start, n.end, n.pitch) for n in ordered_voice],
                    bpm=midi_tempo,
                    quantize_strength=float(quantize_strength),
                    quantize_mode=quantize_mode,
                    grid_div=quantize_grid_div,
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
        backing_dettato.release_models()
        _release_basic_pitch_models(keep_dml=True)
        clear_memory()

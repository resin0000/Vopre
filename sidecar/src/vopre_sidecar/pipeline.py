"""
處理流程協調（無介面）。由 server.py 在背景執行緒呼叫。

兩個入口共用同一段「產出」流程（_produce_outputs）：
- 新歌曲：讀取來源 → 三軌分離 → 產出
- 已處理的歌曲：直接用快取裡的原始分軌 → 產出

產出流程：去混響（可關閉）→ 拍點／調性分析 → 決定 BPM 與前置空白 → 輸出補好空白的分軌
          → 主唱 MIDI → 和聲 MIDI → 各格式匯出與打包

取消只在步驟之間生效（_checkpoint），不中斷進行中的運算；
需要立刻停止時，前端直接結束整個 sidecar 行程（已完成的步驟都在快取裡）。

progress(fraction, stage, step_fraction) 由呼叫端提供：stage 是階段代碼（例如 "sep_vocals"），
step_fraction 是階段內的進度或 None（見 progress.py）；顯示文字由前端依語言決定。
"""
import os
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field

from . import runtime_env  # noqa: F401  # 必須最先載入：設定 CPU 執行緒上限
from .audio_sep import (
    analyze_harmonic_chroma_with_blocks,
    dereverb_stems_for_midi,
    prepare_source_wav,
    probe_source,
    separate_three_stems,
)
from .beat_grid import (
    TEMPO_ANALYSIS_VERSION,
    compute_bar_padding,
    detect_tempo_grid,
    fmt_bpm,
    write_padded_wav,
)
from .config import (
    DEFAULT_DEREVERB,
    compute_device_context,
    gpu_throttle,
    resolve_compute_device,
    resolve_sep_mode,
)
from .i18n import in_each_language, tr
from .midi_transcribe import transcribe_backing_vocal, transcribe_main_vocal
from .music_key import estimate_key, estimate_key_segments, format_key_modulations
from .pack_export import resolve_midi_tempo, write_exports_and_info
from .progress import StepProgress, report_stage
from .song_cache import (
    SongPaths,
    load_meta,
    migrate_legacy_layout,
    resolve_song_paths,
    save_cached_audio,
    save_meta,
)


@dataclass
class MidiSettings:
    """MIDI 設定與匯出格式。"""
    game_model_size: str = "small"
    auto_backing_voices: bool = True
    backing_voices: int = 2
    manual_bpm: float = 0.0
    quantize_strength: float = 0.5
    quantize_mode: str = "smart"  # "smart" | "soft" | "off"
    quantize_grid_div: int = 4  # 4 = 1/16, 8 = 1/32, 16 = 1/64 拍格線
    export_formats: list = field(default_factory=list)
    lyric_options: object = None  # lyric_mapping.LyricOptions；前端還沒有這個選項


GPU_LIMIT_PCT = 80  # 有 GPU 就用 GPU；CPU 上限見 runtime_env


class PipelineCancelled(Exception):
    """使用者要求取消；參數是剛完成的階段代碼。"""

    @property
    def stage(self):
        return self.args[0] if self.args else None


def _checkpoint(cancel_event, finished_stage):
    if cancel_event.is_set():
        raise PipelineCancelled(finished_stage)


# ---------------------------------------------------------------------------
# 處理步驟
# ---------------------------------------------------------------------------
def _separate_new_stems(paths, source_id, url, source_file, use_gpu, device_label, temp_dir, progress, mode_info,
                        cancel_event, inst_file=None, inst_source_id=None):
    """下載／轉檔並重新分離三軌；舊的去混響與分析結果一併作廢。mode_info 見 config.resolve_sep_mode。"""
    meta = {"source_id": source_id, "sep_quality": None, "inst_source_id": inst_source_id}  # 分離到一半失敗時，下次會重新分離
    save_meta(paths, meta)
    for name in ("02_Main_Vocal_dry.flac", "02_Main_Vocal_dry.wav", "03_Backing_Vocal_dry.wav"):
        stale = os.path.join(paths.cache_dir, name)
        if os.path.exists(stale):
            os.remove(stale)

    report_stage(progress, "prepare_audio")
    source_wav = prepare_source_wav(url, source_file, temp_dir)
    _checkpoint(cancel_event, "prepare_audio")
    separate_three_stems(
        source_wav, temp_dir, paths,
        use_gpu=use_gpu, device_label=device_label, progress=progress, sep_info=mode_info,
        inst_file=inst_file,
    )

    meta["sep_quality"] = mode_info["quality_name"]
    save_meta(paths, meta)
    _checkpoint(cancel_event, "sep_karaoke")


def _make_dry_stems(paths, temp_dir, model, meta, progress, use_gpu):
    """
    主唱去混響（只給轉 MIDI 用），結果以無損 FLAC 和所用模型存進快取。
    和聲不做：去混響會把和聲當成殘響削掉。
    """
    (dry_main,) = dereverb_stems_for_midi(
        [paths.raw_main], temp_dir, model, step=StepProgress(progress, "dereverb"), use_gpu=use_gpu,
    )
    save_cached_audio(dry_main, paths.dry_main_target)
    meta["dereverb_model"] = model
    save_meta(paths, meta)


def _dry_stems_ready(paths, meta, model):
    """快取裡的去混響副本是不是這個模型做的。舊快取沒記模型：那時只有效能版的模型。"""
    return paths.has_dry_stems() and meta.get("dereverb_model", DEFAULT_DEREVERB) == model


def _produce_outputs(paths, settings, use_gpu, temp_dir, progress, reused_stems, cancel_event, badge=None,
                     dereverb=DEFAULT_DEREVERB):
    """
    從快取裡的原始分軌產出所有成品，回傳結果 dict。
    dereverb：去混響模型 id；None = 不去混響，直接用原始分軌轉 MIDI。
    """
    meta = load_meta(paths)

    # 1. 只跟原始分軌有關的分析：算過就記在 meta.json，下次重做 MIDI 直接沿用
    with ThreadPoolExecutor(max_workers=1) as pool:
        chroma_job = None
        if meta.get("inst_chroma") is None or meta.get("inst_chroma_blocks") is None:
            chroma_job = pool.submit(analyze_harmonic_chroma_with_blocks, paths.raw_inst)  # 純 CPU，和去混響同時跑
        if dereverb is not None and not _dry_stems_ready(paths, meta, dereverb):
            report_stage(progress, "dereverb")
            _make_dry_stems(paths, temp_dir, dereverb, meta, progress, use_gpu)
            _checkpoint(cancel_event, "dereverb")
        if meta.get("tempo_analysis_version") != TEMPO_ANALYSIS_VERSION:
            report_stage(progress, "beat_grid")
            grid = detect_tempo_grid([paths.raw_inst, paths.raw_main, paths.raw_backing], use_gpu=use_gpu)
            meta["bpm_detected"] = grid.bpm
            meta["first_downbeat_sec"] = grid.first_downbeat_sec
            meta["tempo_confidence"] = grid.confidence
            meta["tempo_analysis_version"] = TEMPO_ANALYSIS_VERSION
        if chroma_job is not None:
            report_stage(progress, "analyze_key")
            meta["inst_chroma"], meta["inst_chroma_blocks"] = chroma_job.result()

    # 2. 決定 BPM 與前置空白，輸出補好空白的分軌
    bpm, bpm_source = resolve_midi_tempo(meta["bpm_detected"], settings.manual_bpm)
    pad_sec = compute_bar_padding(meta["first_downbeat_sec"], bpm)
    meta["bar_padding_sec"] = pad_sec
    save_meta(paths, meta)
    _checkpoint(cancel_event, "analyze_key")

    report_stage(progress, "pad_stems")
    for raw, out in ((paths.raw_inst, paths.out_inst), (paths.raw_main, paths.out_main), (paths.raw_backing, paths.out_backing)):
        write_padded_wav(raw, out, pad_sec)
    if dereverb is not None:
        dry_main = os.path.join(temp_dir, "dry_main_padded.wav")
        write_padded_wav(paths.dry_main, dry_main, pad_sec)
    else:
        dry_main = paths.out_main  # 已補好空白的原始分軌
    backing_wav = paths.out_backing  # 和聲一律用原始分軌（去混響會削掉和聲）
    _checkpoint(cancel_event, "pad_stems")

    # 3. 主唱 MIDI（先用伴奏估全曲調性與轉調區段，讓轉譜在半音間優先選該段調內音）
    report_stage(progress, "main_midi")
    prelim_key = estimate_key(meta["inst_chroma"])
    prelim_mod_segs = estimate_key_segments(meta.get("inst_chroma_blocks"), prelim_key, pad_sec=pad_sec)
    overlap_warnings, f0_curve = transcribe_main_vocal(
        dry_main,
        paths.main_mid,
        midi_tempo=bpm,
        backing_audio_path=backing_wav,
        use_gpu=use_gpu,
        scale_pitch_classes=prelim_key.scale_pitch_classes,
        scale_segments=[(s, e, k.scale_pitch_classes) for s, e, k in prelim_mod_segs],
        quantize_strength=settings.quantize_strength,
        quantize_mode=settings.quantize_mode,
        quantize_grid_div=settings.quantize_grid_div,
        game_model_size=settings.game_model_size,
        return_f0_curve=True,
        lyric_options=settings.lyric_options,
        step=StepProgress(progress, "main_midi"),
    )
    key_info = estimate_key(meta["inst_chroma"], paths.main_mid)  # 再結合主唱音符確認一次
    final_mod_segs = estimate_key_segments(meta.get("inst_chroma_blocks"), key_info, pad_sec=pad_sec)
    meta["key"] = key_info.label
    save_meta(paths, meta)
    _checkpoint(cancel_event, "main_midi")

    # 4. 和聲 MIDI（共用相同的轉調區段與節奏對齊強度）
    report_stage(progress, "backing_midi")
    used_voices = transcribe_backing_vocal(
        backing_wav,
        paths.backing_mid,
        midi_tempo=bpm,
        backing_voices=settings.backing_voices,
        auto_voices=settings.auto_backing_voices,
        main_audio_path=dry_main,
        main_mid_path=paths.main_mid,
        scale_pitch_classes=key_info.scale_pitch_classes,
        scale_segments=[(s, e, k.scale_pitch_classes) for s, e, k in final_mod_segs],
        quantize_strength=settings.quantize_strength,
        quantize_mode=settings.quantize_mode,
        quantize_grid_div=settings.quantize_grid_div,
        use_gpu=use_gpu,
    )
    _checkpoint(cancel_event, "backing_midi")

    # 5. 匯出（不再打包 ZIP，避免多佔一份硬碟空間）
    report_stage(progress, "export")
    summary_md, _ = write_exports_and_info(
        paths,
        paths.song_name,
        bpm=bpm,
        bpm_source=bpm_source,
        key_info=key_info,
        pad_sec=pad_sec,
        badge=badge or ("badge.reused_stems" if reused_stems else "badge.made"),
        tempo_confidence=meta.get("tempo_confidence", 1.0),
        overlap_warnings=overlap_warnings,
        export_formats=settings.export_formats,
        backing_voices_used=used_voices,
        key_modulations=format_key_modulations(final_mod_segs),
        f0_curve=f0_curve,
        synth_language=getattr(settings.lyric_options, "language", "ja") if getattr(settings.lyric_options, "enabled", False) else "ja",
        lyric_options=settings.lyric_options,
    )
    if cancel_event.is_set():
        raise PipelineCancelled("export")
    return {
        "song": paths.song_name,
        "song_dir": paths.song_dir,
        "reused_stems": reused_stems,
        "summary_md": summary_md,
        "bpm": fmt_bpm(bpm),
        "key": in_each_language(lambda: key_info.label),
        "pad_sec": pad_sec,
        "backing_voices": used_voices,
        "stems": {"instrumental": paths.out_inst, "main_vocal": paths.out_main, "backing_vocal": paths.out_backing},
        "midi": {"main_vocal": paths.main_mid, "backing_vocal": paths.backing_mid},
    }


# ---------------------------------------------------------------------------
# 兩條流程
# ---------------------------------------------------------------------------
def run_full_pipeline(url, source_file, sep_mode, reuse_stem_cache, settings, temp_dir, progress, cancel_event,
                      custom_sep=None, dereverb=DEFAULT_DEREVERB, inst_file=None, output_dir=None):
    """
    sep_mode: "fast" / "quality", or "custom" with custom_sep = {"vocals": model id, "karaoke": model id}.
    dereverb: the de-reverb model id, or None to make MIDI from the stems as separated.
    inst_file: optional path to an official high-quality instrumental file to align and use.
    """
    use_gpu, device_label = resolve_compute_device()
    mode_info = resolve_sep_mode(sep_mode, custom_sep)
    inst_source_id = probe_source(None, inst_file)[1] if inst_file else None
    with compute_device_context(use_gpu), gpu_throttle(GPU_LIMIT_PCT if use_gpu else 100):
        report_stage(progress, "probe_source")
        title, source_id = probe_source(url, source_file)
        _checkpoint(cancel_event, "probe_source")
        paths = resolve_song_paths(title, source_id, base_dir=output_dir)  # 同名不同來源會自動加流水編號
        os.makedirs(paths.song_dir, exist_ok=True)
        migrate_legacy_layout(paths)
        if not load_meta(paths):
            save_meta(paths, {"source_id": source_id})

        meta = load_meta(paths)
        stems_ready = (
            reuse_stem_cache
            and meta.get("sep_quality") == mode_info["quality_name"]
            and meta.get("inst_source_id") == inst_source_id
            and paths.has_raw_stems()
        )
        if not stems_ready:
            _separate_new_stems(
                paths, source_id, url, source_file, use_gpu, device_label, temp_dir, progress,
                mode_info=mode_info, cancel_event=cancel_event,
                inst_file=inst_file, inst_source_id=inst_source_id,
            )

        return _produce_outputs(
            paths, settings, use_gpu, temp_dir, progress, reused_stems=stems_ready, cancel_event=cancel_event,
            dereverb=dereverb,
        )


def run_midi_only_pipeline(song_name, settings, temp_dir, progress, cancel_event, dereverb=DEFAULT_DEREVERB,
                           output_dir=None):
    paths = SongPaths(song_name, base_dir=output_dir)
    migrate_legacy_layout(paths)
    if not paths.has_raw_stems():
        raise FileNotFoundError(tr("error.song_stems_missing"))

    use_gpu, _ = resolve_compute_device()
    with compute_device_context(use_gpu), gpu_throttle(GPU_LIMIT_PCT if use_gpu else 100):
        return _produce_outputs(
            paths, settings, use_gpu, temp_dir, progress, reused_stems=True, cancel_event=cancel_event,
            badge="badge.midi_only", dereverb=dereverb,
        )

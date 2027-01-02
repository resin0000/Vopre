"""
處理流程協調（無介面）。由 server.py 在背景執行緒呼叫。

兩個入口共用同一段「產出」流程（_produce_outputs）：
- 新歌曲：讀取來源 → 三軌分離（快取裡有同一來源、同一分離設定的分軌就直接沿用）→ 產出
- 已處理的歌曲：直接用快取裡的原始分軌 → 產出
MMO 也共用同一份分軌快取（_prepare_stems），只是最後改成混出 Inst + Backing。
快取放在資料夾裡（song_cache.SONG_CACHE_DIR），輸出資料夾只放成品。

產出流程：去混響（可關閉）→ 拍點／調性分析 → 決定 BPM 與前置空白 → 輸出補好空白的分軌
          → 主唱 MIDI → 和聲 MIDI → 靜音影片（YouTube 來源） → 各格式匯出與打包

取消只在步驟之間生效（_checkpoint），不中斷進行中的運算；
需要立刻停止時，前端直接結束整個 sidecar 行程（已完成的步驟都在快取裡）。

progress(fraction, stage, step_fraction) 由呼叫端提供：stage 是階段代碼（例如 "sep_vocals"），
step_fraction 是階段內的進度或 None（見 progress.py）；顯示文字由前端依語言決定。
on_song(歌名, 資料夾) 在知道是哪首歌、還沒寫入它的任何檔案時呼叫一次。
"""
import os
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field

import soundfile as sf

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
    PROJECT_FORMATS,
    compute_device_context,
    gpu_throttle,
    resolve_compute_device,
    resolve_sep_mode,
)
from .file_locks import retry_locked, wait_unlocked
from .i18n import in_each_language, tr
from .midi_transcribe import transcribe_backing_vocal, transcribe_main_vocal
from .mmo_export import mix_mmo_audio
from .music_key import estimate_key, estimate_key_segments, parse_key
from .pack_export import resolve_midi_tempo, write_exports_and_info
from .preview import mmo_tracks, parse_midi, save_original, stem_tracks
from .progress import StepProgress, report_stage
from .song_cache import (
    MMO_FORMATS,
    bring_up_to_date,
    claim_output_dir,
    corrected_bpm,
    load_marker,
    load_meta,
    marked_lead_in,
    marked_midi_lead_in,
    migrate_legacy_layout,
    redo_paths,
    resolve_song_paths,
    save_cached_audio,
    save_meta,
    set_corrected_bpm,
    touch_last_used,
    update_marker,
)
from .song_library import remember_song_folder
from .source_video import sync_video, youtube_url
from .user_errors import UserError


@dataclass
class MidiSettings:
    """MIDI 設定與匯出格式。"""
    game_model_size: str = "small"
    auto_backing_voices: bool = True
    backing_voices: int = 2
    manual_bpm: float = 0.0
    remember_bpm: bool = False  # 工作完成後把 manual_bpm 記成這首歌的速度
    quantize_strength: float = 0.5
    quantize_mode: str = "smart"  # "smart" | "soft" | "off"
    quantize_grid_div: int = 4  # 4 = 1/16, 8 = 1/32, 16 = 1/64 拍格線
    export_formats: list = field(default_factory=list)
    lyric_options: object = None  # lyric_mapping.LyricOptions；None = 不處理歌詞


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
    last_output_dir = load_meta(paths).get("output_dir")  # 留著才找得到上次的資料夾（remember_output_dir 要從那裡接續速度）
    meta = {"source_id": source_id, "sep_quality": None, "inst_source_id": inst_source_id}  # 分離到一半失敗時，下次會重新分離
    if last_output_dir:
        meta["output_dir"] = last_output_dir
    save_meta(paths, meta)
    for name in ("02_Main_Vocal_dry.flac", "02_Main_Vocal_dry.wav", "03_Backing_Vocal_dry.wav"):
        stale = os.path.join(paths.cache_dir, name)
        if os.path.exists(stale):
            os.remove(stale)

    report_stage(progress, "prepare_audio")
    source_wav = prepare_source_wav(url, source_file, temp_dir)
    _checkpoint(cancel_event, "prepare_audio")
    save_original(source_wav, paths)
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


def _make_video(paths, out_path, audio_path, pad_sec, wanted, use_gpu, temp_dir, progress, cancel_event):
    """對齊 audio_path（成品音檔）做靜音影片。回傳 ((路徑, 秒數) 或 None, 是否失敗)。"""
    meta = load_meta(paths)
    duration = sf.info(audio_path).duration
    video, failed = sync_video(
        meta, out_path, youtube_url(meta.get("source_id")), pad_sec, duration, wanted, use_gpu, temp_dir, progress,
    )
    save_meta(paths, meta)
    _checkpoint(cancel_event, "video")
    return ((video, duration) if video else None), failed


def _remember_bpm(paths, settings, meta):
    """所有成品都寫好後才呼叫。選的速度和偵測值相同時改成不記，回到「自動偵測」。"""
    bpm, source = resolve_midi_tempo(None, settings.manual_bpm)
    if not settings.remember_bpm or source != "bpm.source.manual":
        return
    detected = meta.get("bpm_detected")
    if detected is not None and bpm == resolve_midi_tempo(detected)[0]:
        bpm = None
    set_corrected_bpm(paths, meta.get("source_id"), bpm)


def _kept_bpm(paths, run_main_midi, run_backing_midi):
    """
    只做其中一個 MIDI 時，資料夾裡留著的另一個是什麼速度；兩個要對得上，所以這次也得用它。
    沒有留著的、讀不懂、或裡面沒有音符（沒有和聲的歌）時是 None。
    """
    if bool(run_main_midi) == bool(run_backing_midi):
        return None
    path = paths.backing_mid if run_main_midi else paths.main_mid

    def read():
        with open(path, "rb") as f:
            return f.read()

    try:
        parsed = parse_midi(retry_locked(read))
    except FileNotFoundError:
        return None
    except PermissionError as exc:  # 不能當成沒有這個檔
        raise UserError("error.file_in_use", path=path) from exc
    return parsed[0] if parsed is not None and parsed[1] else None


def _song_tempo(detected, settings, corrected, kept):
    """這次用的 (BPM, 來源的訊息鍵)。kept 見 _kept_bpm：有的話就用它，手動指定了別的速度則不能做。"""
    bpm, source = resolve_midi_tempo(detected, settings.manual_bpm, corrected)
    if kept is None or bpm == kept:
        return bpm, source
    if source == "bpm.source.manual":
        raise UserError("error.tempo_differs", bpm=fmt_bpm(kept))
    return kept, "bpm.source.kept"


def _check_tempo(paths, settings, run_main_midi, run_backing_midi):
    """指定的速度和留著的 MIDI 不合時，在前端放開檔案、寫入任何東西之前就丟出錯誤。"""
    _song_tempo(None, settings, None, _kept_bpm(paths, run_main_midi, run_backing_midi))


def _name_song(paths, progress, on_song):
    """告訴前端這是哪首歌（它要先放開正在播的檔案），接著馬上送一次進度把歌名帶出去。"""
    if on_song is not None:
        on_song(paths.song_name, paths.song_dir)
        report_stage(progress, "probe_source")


def _claim_output_dir(paths):
    """寫入成品前：確認資料夾是這首歌的並記下來。回傳更新後的 meta。"""
    meta = load_meta(paths)
    claim_output_dir(paths, meta)
    remember_song_folder(paths)
    return meta


def _write_stems(paths, source_id, pad_sec):
    """輸出補好空白的三軌，並在標記檔記下補了幾秒。換到一半中斷時寧可沒有紀錄，也不留錯的。"""
    pairs = ((paths.raw_inst, paths.out_inst), (paths.raw_main, paths.out_main), (paths.raw_backing, paths.out_backing))
    wait_unlocked(*(out for _, out in pairs))
    if marked_lead_in(paths) != pad_sec:
        update_marker(paths, source_id, lead_in_sec=None)
    for raw, out in pairs:
        write_padded_wav(raw, out, pad_sec)
    update_marker(paths, source_id, lead_in_sec=pad_sec)


def _detect_tempo(paths, meta, use_gpu):
    """偵測速度與第一個強拍，記在 meta（由呼叫端存檔）。"""
    grid = detect_tempo_grid([paths.raw_inst, paths.raw_main, paths.raw_backing], use_gpu=use_gpu)
    meta["bpm_detected"] = grid.bpm
    meta["first_downbeat_sec"] = grid.first_downbeat_sec
    meta["tempo_confidence"] = grid.confidence
    meta["tempo_analysis_version"] = TEMPO_ANALYSIS_VERSION


def _produce_outputs(paths, settings, use_gpu, temp_dir, progress, reused_stems, cancel_event, badge=None,
                     dereverb=DEFAULT_DEREVERB, run_main_midi=True, run_backing_midi=True, keep_video=False):
    """
    從快取裡的原始分軌產出所有成品，回傳結果 dict。
    dereverb：去混響模型 id；None = 不去混響，直接用原始分軌轉 MIDI。
    """
    meta = _claim_output_dir(paths)
    source_id = meta.get("source_id")
    corrected = corrected_bpm(paths, source_id)
    any_midi = bool(run_main_midi or run_backing_midi)
    if not any_midi:
        # 速度和調性照樣寫出來。只有工程檔需要格線，其他情況分軌維持原樣、不補空白
        if meta.get("tempo_analysis_version") != TEMPO_ANALYSIS_VERSION:
            report_stage(progress, "beat_grid")
            _detect_tempo(paths, meta, use_gpu)
        if meta.get("inst_chroma") is None or meta.get("inst_chroma_blocks") is None:
            report_stage(progress, "analyze_key")
            meta["inst_chroma"], meta["inst_chroma_blocks"] = analyze_harmonic_chroma_with_blocks(paths.raw_inst)
        bpm, bpm_source = resolve_midi_tempo(meta["bpm_detected"], settings.manual_bpm, corrected)
        pad_sec = 0.0
        if PROJECT_FORMATS.intersection(settings.export_formats or ()):
            pad_sec = meta["bar_padding_sec"] = compute_bar_padding(meta["first_downbeat_sec"], bpm)
        # 歌曲已經記下調性（做 MIDI 時加上主唱音符判斷的）就沿用
        marked_key = (load_marker(paths) or {}).get("key")
        key_info = parse_key(marked_key) or parse_key(meta.get("key")) or estimate_key(meta["inst_chroma"])
        mod_segs = estimate_key_segments(meta.get("inst_chroma_blocks"), key_info, pad_sec=pad_sec)
        meta["key"] = key_info.label
        save_meta(paths, meta)
        if key_info.known:
            update_marker(paths, source_id, key=key_info.code)
        _checkpoint(cancel_event, "analyze_key")

        report_stage(progress, "pad_stems")
        _write_stems(paths, source_id, pad_sec)
        _checkpoint(cancel_event, "pad_stems")
        video, video_failed = _make_video(
            paths, paths.video, paths.out_inst, pad_sec, keep_video, use_gpu, temp_dir, progress, cancel_event,
        )
        report_stage(progress, "export")
        summary_md, _ = write_exports_and_info(
            paths,
            paths.song_name,
            bpm=bpm,
            bpm_source=bpm_source,
            key_info=key_info,
            pad_sec=pad_sec,
            tempo_confidence=meta.get("tempo_confidence", 1.0),
            key_segments=mod_segs,
            badge=badge or ("badge.reused_stems" if reused_stems else "badge.stems_only"),
            export_formats=settings.export_formats,
            backing_voices_used=None,
            main_midi=False,
            backing_midi=False,
            lyric_options=settings.lyric_options,
            video=video,
            video_failed=video_failed,
        )
        _checkpoint(cancel_event, "export")
        _remember_bpm(paths, settings, meta)
        return {
            "song": paths.song_name,
            "song_dir": paths.song_dir,
            "mode": "separate",
            "reused_stems": reused_stems,
            "summary_md": summary_md,
            "bpm": fmt_bpm(bpm),
            "key": in_each_language(lambda: key_info.label),
            "pad_sec": pad_sec,
            "backing_voices": 0,
            "stems": {"instrumental": paths.out_inst, "main_vocal": paths.out_main, "backing_vocal": paths.out_backing},
            "midi": {},
            "preview": stem_tracks(paths, pad_sec),
        }

    effective_dereverb = dereverb if run_main_midi else None

    # 1. 只跟原始分軌有關的分析：算過就記在 meta.json，下次重做 MIDI 直接沿用
    with ThreadPoolExecutor(max_workers=1) as pool:
        chroma_job = None
        if meta.get("inst_chroma") is None or meta.get("inst_chroma_blocks") is None:
            chroma_job = pool.submit(analyze_harmonic_chroma_with_blocks, paths.raw_inst)  # 純 CPU，和去混響同時跑
        if effective_dereverb is not None and not _dry_stems_ready(paths, meta, effective_dereverb):
            report_stage(progress, "dereverb")
            _make_dry_stems(paths, temp_dir, effective_dereverb, meta, progress, use_gpu)
            _checkpoint(cancel_event, "dereverb")
        if meta.get("tempo_analysis_version") != TEMPO_ANALYSIS_VERSION:
            report_stage(progress, "beat_grid")
            _detect_tempo(paths, meta, use_gpu)
        if chroma_job is not None:
            report_stage(progress, "analyze_key")
            meta["inst_chroma"], meta["inst_chroma_blocks"] = chroma_job.result()

    # 2. 決定 BPM 與前置空白，輸出補好空白的分軌
    #    有留著的 MIDI 時空白也要和它一樣；重新分離後第一拍可能偵測得不同，不能重算
    kept = _kept_bpm(paths, run_main_midi, run_backing_midi)
    bpm, bpm_source = _song_tempo(meta["bpm_detected"], settings, corrected, kept)
    midi_lead_in = marked_midi_lead_in(paths)
    if kept is not None and midi_lead_in is not None:
        pad_sec = midi_lead_in
    else:
        pad_sec = compute_bar_padding(meta["first_downbeat_sec"], bpm)
    meta["bar_padding_sec"] = pad_sec
    save_meta(paths, meta)
    _checkpoint(cancel_event, "analyze_key")

    report_stage(progress, "pad_stems")
    _write_stems(paths, source_id, pad_sec)
    if effective_dereverb is not None:
        dry_main = os.path.join(temp_dir, "dry_main_padded.wav")
        write_padded_wav(paths.dry_main, dry_main, pad_sec)
    else:
        dry_main = paths.out_main  # 已補好空白的原始分軌
    backing_wav = paths.out_backing  # 和聲一律用原始分軌（去混響會削掉和聲）
    _checkpoint(cancel_event, "pad_stems")

    # 3. 主唱 MIDI（先用伴奏估全曲調性與轉調區段，讓轉譜在半音間優先選該段調內音）
    prelim_key = estimate_key(meta["inst_chroma"])
    prelim_mod_segs = estimate_key_segments(meta.get("inst_chroma_blocks"), prelim_key, pad_sec=pad_sec)
    if midi_lead_in != pad_sec:
        update_marker(paths, source_id, midi_lead_in_sec=None)  # 和 _write_stems 一樣：中斷時寧可沒有紀錄
    if run_main_midi:
        report_stage(progress, "main_midi")
        wait_unlocked(paths.main_mid)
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
        _checkpoint(cancel_event, "main_midi")
    else:
        overlap_warnings, f0_curve = [], None
        key_info, final_mod_segs = prelim_key, prelim_mod_segs
    meta["key"] = key_info.label
    save_meta(paths, meta)
    if key_info.known:
        update_marker(paths, source_id, key=key_info.code)

    # 4. 和聲 MIDI（共用相同的轉調區段與節奏對齊強度）
    used_voices = None
    if run_backing_midi:
        report_stage(progress, "backing_midi")
        wait_unlocked(paths.backing_mid)
        used_voices = transcribe_backing_vocal(
            backing_wav,
            paths.backing_mid,
            midi_tempo=bpm,
            backing_voices=settings.backing_voices,
            auto_voices=settings.auto_backing_voices,
            main_audio_path=dry_main,
            main_mid_path=paths.main_mid if run_main_midi else None,
            scale_pitch_classes=key_info.scale_pitch_classes,
            scale_segments=[(s, e, k.scale_pitch_classes) for s, e, k in final_mod_segs],
            quantize_strength=settings.quantize_strength,
            quantize_mode=settings.quantize_mode,
            quantize_grid_div=settings.quantize_grid_div,
            use_gpu=use_gpu,
        )
        update_marker(paths, source_id, backing_voices=int(used_voices or 0))
        _checkpoint(cancel_event, "backing_midi")
    update_marker(paths, source_id, midi_lead_in_sec=pad_sec)

    video, video_failed = _make_video(
        paths, paths.video, paths.out_inst, pad_sec, keep_video, use_gpu, temp_dir, progress, cancel_event,
    )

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
        key_segments=final_mod_segs,
        f0_curve=f0_curve,
        synth_language=getattr(settings.lyric_options, "language", "ja") if getattr(settings.lyric_options, "enabled", False) else "ja",
        lyric_options=settings.lyric_options,
        main_midi=run_main_midi,
        backing_midi=run_backing_midi,
        video=video,
        video_failed=video_failed,
    )
    if cancel_event.is_set():
        raise PipelineCancelled("export")
    _remember_bpm(paths, settings, meta)
    midi_out = {}
    if run_main_midi and os.path.exists(paths.main_mid):
        midi_out["main_vocal"] = paths.main_mid
    if run_backing_midi and os.path.exists(paths.backing_mid):
        midi_out["backing_vocal"] = paths.backing_mid
    return {
        "song": paths.song_name,
        "song_dir": paths.song_dir,
        "mode": "separate",
        "reused_stems": reused_stems,
        "summary_md": summary_md,
        "bpm": fmt_bpm(bpm),
        "key": in_each_language(lambda: key_info.label),
        "pad_sec": pad_sec,
        "backing_voices": used_voices or 0,
        "stems": {"instrumental": paths.out_inst, "main_vocal": paths.out_main, "backing_vocal": paths.out_backing},
        "midi": midi_out,
        "preview": stem_tracks(paths, pad_sec),
    }


# ---------------------------------------------------------------------------
# 流程入口
# ---------------------------------------------------------------------------
def _effective_gpu_choice(use_gpu_pref):
    return resolve_compute_device("auto" if use_gpu_pref else "cpu")


def _effective_throttle(use_gpu, gpu_limit_pct):
    if not use_gpu:
        return 100
    return max(25, min(100, int(gpu_limit_pct or 100)))


def _prepare_stems(url, source_file, sep_mode, custom_sep, inst_file, reuse_stem_cache, output_dir,
                   use_gpu, device_label, temp_dir, progress, cancel_event, inst_url=None, on_song=None, check=None):
    """
    找出（或建立）這首歌的快取，需要時才重新分離三軌。回傳 (SongPaths, 是否沿用了快取的分軌)。
    快取在資料夾裡，所以換輸出資料夾、或改做 MMO，同一來源都會沿用同一份分軌。
    官方伴奏可給本機檔（inst_file）或 YouTube 連結（inst_url）；連結只在真的要重新分離時才下載。
    check(paths)：一知道是哪首歌就呼叫，這次不能做的話由它丟出錯誤。
    """
    mode_info = resolve_sep_mode(sep_mode, custom_sep)
    if inst_url:
        inst_source_id = probe_source(inst_url, None)[1]
    else:
        inst_source_id = probe_source(None, inst_file)[1] if inst_file else None
    report_stage(progress, "probe_source")
    title, source_id = probe_source(url, source_file)
    _checkpoint(cancel_event, "probe_source")
    paths = resolve_song_paths(title, source_id, base_dir=output_dir)  # 同名不同來源會自動加流水編號
    if check is not None:
        check(paths)
    _name_song(paths, progress, on_song)
    touch_last_used(paths)
    migrate_legacy_layout(paths)
    meta = load_meta(paths)
    if meta.get("source_id") is None:  # 新歌，或舊版沒有記來源的快取
        meta["source_id"] = source_id
        save_meta(paths, meta)

    stems_ready = bool(
        reuse_stem_cache
        and meta.get("sep_quality") == mode_info["quality_name"]
        and meta.get("inst_source_id") == inst_source_id
        and paths.has_raw_stems()
    )
    if not stems_ready:
        if inst_url:
            report_stage(progress, "prepare_audio")
            inst_dir = os.path.join(temp_dir, "official_inst")
            os.makedirs(inst_dir, exist_ok=True)
            inst_file = prepare_source_wav(inst_url, None, inst_dir)
            _checkpoint(cancel_event, "prepare_audio")
        _separate_new_stems(
            paths, source_id, url, source_file, use_gpu, device_label, temp_dir, progress,
            mode_info=mode_info, cancel_event=cancel_event,
            inst_file=inst_file, inst_source_id=inst_source_id,
        )
    return paths, stems_ready


def run_full_pipeline(url, source_file, sep_mode, reuse_stem_cache, settings, temp_dir, progress, cancel_event,
                      custom_sep=None, dereverb=DEFAULT_DEREVERB, inst_file=None, inst_url=None, output_dir=None,
                      run_main_midi=True, run_backing_midi=True, use_gpu_pref=True, gpu_limit_pct=100, keep_video=False,
                      on_song=None):
    """
    sep_mode: "fast" / "quality", or "custom" with custom_sep = {"vocals": model id, "karaoke": model id}.
    dereverb: the de-reverb model id, or None to make MIDI from the stems as separated.
    inst_file / inst_url: optional official instrumental (a local file or a YouTube link) to align and use.
    keep_video: for a YouTube source, also keep its video, muted and aligned with the stems.
    """
    use_gpu, device_label = _effective_gpu_choice(use_gpu_pref)
    with compute_device_context(use_gpu), gpu_throttle(_effective_throttle(use_gpu, gpu_limit_pct)):
        paths, stems_ready = _prepare_stems(
            url, source_file, sep_mode, custom_sep, inst_file, reuse_stem_cache, output_dir,
            use_gpu, device_label, temp_dir, progress, cancel_event, inst_url=inst_url, on_song=on_song,
            check=lambda paths: _check_tempo(paths, settings, run_main_midi, run_backing_midi),
        )
        return _produce_outputs(
            paths, settings, use_gpu, temp_dir, progress, reused_stems=stems_ready, cancel_event=cancel_event,
            dereverb=dereverb, run_main_midi=run_main_midi, run_backing_midi=run_backing_midi,
            keep_video=keep_video,
        )


def _open_saved_song(song_name, song_dir, output_dir, progress, on_song, check=None):
    """要重做的歌這次寫到哪裡；不能寫（或 check(paths) 不同意）的話在碰任何檔案之前就丟出錯誤。"""
    home, target = redo_paths(song_name, song_dir, output_dir)
    if check is not None:
        check(target)
    _name_song(target, progress, on_song)
    bring_up_to_date(home)
    touch_last_used(target)
    return target


def run_midi_only_pipeline(song_name, settings, temp_dir, progress, cancel_event, dereverb=DEFAULT_DEREVERB,
                           output_dir=None, run_main_midi=True, run_backing_midi=True,
                           use_gpu_pref=True, gpu_limit_pct=100, song_dir=None, on_song=None):
    """song_dir：使用者打開的那個歌曲資料夾（同名的歌可能不只一首）；沒給就用快取記下的。"""
    paths = _open_saved_song(
        song_name, song_dir, output_dir, progress, on_song,
        check=lambda paths: _check_tempo(paths, settings, run_main_midi, run_backing_midi),
    )

    use_gpu, _ = _effective_gpu_choice(use_gpu_pref)
    with compute_device_context(use_gpu), gpu_throttle(_effective_throttle(use_gpu, gpu_limit_pct)):
        return _produce_outputs(
            paths, settings, use_gpu, temp_dir, progress, reused_stems=True, cancel_event=cancel_event,
            badge="badge.midi_only", dereverb=dereverb,
            run_main_midi=run_main_midi, run_backing_midi=run_backing_midi,
        )


def run_mmo_pipeline(url, source_file, song_name, sep_mode, temp_dir, progress, cancel_event,
                     custom_sep=None, inst_file=None, inst_url=None, output_dir=None, backing_gain_db=0.0,
                     mmo_format="wav", use_gpu_pref=True, gpu_limit_pct=100, reuse_stem_cache=True, keep_video=False,
                     song_dir=None, on_song=None):
    """
    Music Minus One：只混出 Inst + Backing 單一音檔，輸出資料夾不放 Main_Vocal 與 MIDI。
    分軌和「分離＋MIDI」共用資料夾裡的同一份快取：做過的歌不必再分離一次。
    """
    use_gpu, device_label = _effective_gpu_choice(use_gpu_pref)
    ext = mmo_format if mmo_format in MMO_FORMATS else "wav"

    with compute_device_context(use_gpu), gpu_throttle(_effective_throttle(use_gpu, gpu_limit_pct)):
        if song_name is not None:
            paths = _open_saved_song(song_name, song_dir, output_dir, progress, on_song)
            reused = True
        else:
            paths, reused = _prepare_stems(
                url, source_file, sep_mode, custom_sep, inst_file, reuse_stem_cache, output_dir,
                use_gpu, device_label, temp_dir, progress, cancel_event, inst_url=inst_url, on_song=on_song,
            )
        title = paths.song_name
        out_dir = paths.song_dir
        inst_wav, backing_wav = paths.raw_inst, paths.raw_backing
        _claim_output_dir(paths)

        report_stage(progress, "mix_mmo")
        os.makedirs(out_dir, exist_ok=True)
        mmo_out_path = paths.mmo(ext)
        out_name = os.path.basename(mmo_out_path)
        wait_unlocked(mmo_out_path)
        mix_mmo_audio(inst_wav, backing_wav, mmo_out_path, backing_gain_db=backing_gain_db, audio_format=ext)
        _checkpoint(cancel_event, "mix_mmo")
        video, video_failed = _make_video(
            paths, paths.mmo_video, mmo_out_path, 0.0, keep_video, use_gpu, temp_dir, progress, cancel_event,
        )

        report_stage(progress, "export")
        gain_txt = f"{backing_gain_db:+.1f} dB" if abs(backing_gain_db) >= 0.05 else "0 dB"

        def _summary():
            lines = [
                "### " + title + tr("punct.parenthesized", value=tr("badge.mmo")),
                tr("summary.mmo_file", name=out_name),
                tr("summary.mmo_gain", gain=gain_txt),
            ]
            if video:
                lines.append(tr("summary.video_file", name=os.path.basename(video[0])))
            if video_failed:
                lines.append(tr("summary.video_failed"))
            return "\n".join(lines)

        return {
            "song": title,
            "song_dir": out_dir,
            "mode": "mmo",
            "reused_stems": reused,
            "summary_md": in_each_language(_summary),
            "bpm": "",
            "key": {},
            "pad_sec": 0.0,
            "backing_voices": 0,
            "stems": {"mmo": mmo_out_path},
            "midi": {},
            "preview": mmo_tracks(paths, mmo_out_path),
        }

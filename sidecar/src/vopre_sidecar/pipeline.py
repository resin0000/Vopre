"""
處理流程協調（無介面）。由 api.py 在背景執行緒呼叫。

每個入口都拿兩樣東西：JobOptions（使用者要什麼，由 api.py 填）和 JobRun（這次執行的裝置、進度、取消）。
新增選項時只要加在 JobOptions 和 api.py，中間各步驟不必一層層多傳一個參數。

兩個入口共用同一段「產出」流程（_produce_outputs）：
- 新歌曲：讀取來源 → 三軌分離（快取裡有同一來源、同一分離設定的分軌就直接沿用）→ 產出
- 已處理的歌曲：直接用快取裡的原始分軌 → 產出
MMO 也共用同一份分軌快取（_prepare_stems），只是最後改成混出 Inst + Backing。
快取放在資料夾裡（song_cache.SONG_CACHE_DIR），輸出資料夾只放成品。

產出流程：去混響（可關閉）→ 拍點／調性分析 → 決定 BPM 與前置空白 → 輸出補好空白的分軌
          → 主唱 MIDI → 和聲 MIDI → 靜音影片（YouTube 來源） → 各格式匯出與打包

取消只在步驟之間生效（JobRun.checkpoint），不中斷進行中的運算；
需要立刻停止時，前端直接結束整個 sidecar 行程（已完成的步驟都在快取裡）。

progress(fraction, stage, step_fraction) 由呼叫端提供：stage 是階段代碼（例如 "sep_vocals"），
step_fraction 是階段內的進度或 None（見 progress.py）；顯示文字由前端依語言決定。
on_song(歌名, 資料夾) 在知道是哪首歌、還沒寫入它的任何檔案時呼叫一次。
"""
import os
import threading
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from dataclasses import dataclass, field, replace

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
from .duet import (
    duet_in_folder,
    separate_duet,
    write_duet_harmony_midi,
    write_duet_lead_midi,
    write_duet_outputs,
)
from .file_locks import retry_locked, wait_unlocked
from .i18n import in_each_language, tr
from .midi_transcribe import transcribe_backing_vocal, transcribe_main_vocal
from .mmo_export import mix_mmo_audio
from .music_key import estimate_key, estimate_key_segments, parse_key
from .pack_export import SongReport, resolve_midi_tempo, write_exports_and_info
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
from .vocal_postproc import QuantizeConfig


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

    @property
    def quantize(self):
        return QuantizeConfig(self.quantize_mode, self.quantize_strength or 0.0, self.quantize_grid_div)


@dataclass
class JobOptions:
    """使用者這次要做什麼。來源是 url、source_file、song_name 三選一。"""
    url: str | None = None
    source_file: str | None = None
    song_name: str | None = None  # 已處理過的歌
    song_dir: str | None = None  # 使用者打開的那個歌曲資料夾（同名的歌可能不只一首）；沒給就用快取記下的
    output_dir: str | None = None

    sep_mode: str | None = "fast"  # config.SEP_MODES 的其中一檔，或 "custom"（用 custom_sep 指定的模型）
    custom_sep: dict | None = None  # {"vocals": 模型 id, "karaoke": 模型 id}
    reuse_stem_cache: bool = True
    inst_file: str | None = None  # 官方伴奏：本機檔或 YouTube 連結，對齊後直接拿來當伴奏
    inst_url: str | None = None
    duet: str | None = None  # config.DUET_MODELS 的其中一種（對唱分離），None = 關閉

    run_main_midi: bool = True
    run_backing_midi: bool = True
    dereverb: str | None = DEFAULT_DEREVERB  # 去混響模型 id；None = 直接用原始分軌轉 MIDI
    midi: MidiSettings = field(default_factory=MidiSettings)

    mmo_format: str = "wav"
    mmo_backing_gain_db: float = 0.0

    keep_video: bool = False  # YouTube 來源另外留下影片：靜音、和分軌對齊
    use_gpu: bool = True
    gpu_limit_pct: int = 100


@dataclass
class JobRun:
    """這次執行的環境，每個步驟都會用到。use_gpu 和 device_label 由 _on_device 決定。"""
    temp_dir: str
    progress: Callable | None
    cancel_event: threading.Event
    on_song: Callable | None = None
    use_gpu: bool = False
    device_label: str = ""

    def report(self, stage):
        report_stage(self.progress, stage)

    def checkpoint(self, finished_stage):
        if self.cancel_event.is_set():
            raise PipelineCancelled(finished_stage)


class PipelineCancelled(Exception):
    """使用者要求取消；參數是剛完成的階段代碼。"""

    @property
    def stage(self):
        return self.args[0] if self.args else None


# ---------------------------------------------------------------------------
# 處理步驟
# ---------------------------------------------------------------------------
def _separate_new_stems(paths, source_id, options, run, mode_info, inst_file=None, inst_source_id=None):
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

    run.report("prepare_audio")
    source_wav = prepare_source_wav(options.url, options.source_file, run.temp_dir)
    run.checkpoint("prepare_audio")
    save_original(source_wav, paths)
    separate_three_stems(
        source_wav, run.temp_dir, paths,
        use_gpu=run.use_gpu, device_label=run.device_label, progress=run.progress, sep_info=mode_info,
        inst_file=inst_file,
    )

    meta["sep_quality"] = mode_info["quality_name"]
    save_meta(paths, meta)
    run.checkpoint("sep_karaoke")


def _make_dry_stems(paths, model, meta, run):
    """
    主唱去混響（只給轉 MIDI 用），結果以無損 FLAC 和所用模型存進快取。
    和聲不做：去混響會把和聲當成殘響削掉。
    """
    (dry_main,) = dereverb_stems_for_midi(
        [paths.raw_main], run.temp_dir, model, step=StepProgress(run.progress, "dereverb"), use_gpu=run.use_gpu,
    )
    save_cached_audio(dry_main, paths.dry_main_target)
    meta["dereverb_model"] = model
    save_meta(paths, meta)


def _dry_stems_ready(paths, meta, model):
    """快取裡的去混響副本是不是這個模型做的。舊快取沒記模型：那時只有效能版的模型。"""
    return paths.has_dry_stems() and meta.get("dereverb_model", DEFAULT_DEREVERB) == model


def _make_video(paths, out_path, audio_path, pad_sec, wanted, run):
    """對齊 audio_path（成品音檔）做靜音影片。回傳 ((路徑, 秒數) 或 None, 是否失敗)。"""
    meta = load_meta(paths)
    duration = sf.info(audio_path).duration
    video, failed = sync_video(
        meta, out_path, youtube_url(meta.get("source_id")), pad_sec, duration, wanted,
        run.use_gpu, run.temp_dir, run.progress,
    )
    save_meta(paths, meta)
    run.checkpoint("video")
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


def _check_tempo(paths, options):
    """指定的速度和留著的 MIDI 不合時，在前端放開檔案、寫入任何東西之前就丟出錯誤。"""
    _song_tempo(None, options.midi, None, _kept_bpm(paths, options.run_main_midi, options.run_backing_midi))


def _name_song(paths, run):
    """告訴前端這是哪首歌（它要先放開正在播的檔案），接著馬上送一次進度把歌名帶出去。"""
    if run.on_song is not None:
        run.on_song(paths.song_name, paths.song_dir)
        run.report("probe_source")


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


def _tempo_known(meta):
    return meta.get("tempo_analysis_version") == TEMPO_ANALYSIS_VERSION


def _chroma_known(meta):
    return meta.get("inst_chroma") is not None and meta.get("inst_chroma_blocks") is not None


def _detect_tempo(paths, meta, run):
    """偵測速度與第一個強拍，記在 meta（由呼叫端存檔）。"""
    run.report("beat_grid")
    grid = detect_tempo_grid([paths.raw_inst, paths.raw_main, paths.raw_backing], use_gpu=run.use_gpu)
    meta["bpm_detected"] = grid.bpm
    meta["first_downbeat_sec"] = grid.first_downbeat_sec
    meta["tempo_confidence"] = grid.confidence
    meta["tempo_analysis_version"] = TEMPO_ANALYSIS_VERSION


def _save_key(paths, meta, key_info):
    meta["key"] = key_info.label
    save_meta(paths, meta)
    if key_info.known:
        update_marker(paths, meta.get("source_id"), key=key_info.code)


def _scale_segments(key_segments):
    """轉調區段換成轉譜要的形式：[(開始秒, 結束秒, 調內音級)]。"""
    return [(start, end, key.scale_pitch_classes) for start, end, key in key_segments]


def _analyse_for_midi(paths, meta, dereverb, run):
    """只跟原始分軌有關的分析：算過就記在 meta.json，下次重做 MIDI 直接沿用。"""
    with ThreadPoolExecutor(max_workers=1) as pool:
        chroma_job = None
        if not _chroma_known(meta):
            chroma_job = pool.submit(analyze_harmonic_chroma_with_blocks, paths.raw_inst)  # 純 CPU，和去混響同時跑
        if dereverb is not None and not _dry_stems_ready(paths, meta, dereverb):
            run.report("dereverb")
            _make_dry_stems(paths, dereverb, meta, run)
            run.checkpoint("dereverb")
        if not _tempo_known(meta):
            _detect_tempo(paths, meta, run)
        if chroma_job is not None:
            run.report("analyze_key")
            meta["inst_chroma"], meta["inst_chroma_blocks"] = chroma_job.result()


def _make_main_midi(paths, options, meta, report, dry_main, dereverb, run):
    """主唱 MIDI。先用伴奏估的調性讓轉譜在半音間優先選調內音，轉完再結合主唱音符確認一次調性。"""
    run.report("main_midi")
    main_step = StepProgress(run.progress, "main_midi")
    song_share = 1 / 3 if report.duet_files else 1.0  # 有對唱分軌時，三份主唱平分這一段進度
    wait_unlocked(paths.main_mid)
    report.overlap_warnings = transcribe_main_vocal(
        dry_main,
        paths.main_mid,
        midi_tempo=report.bpm,
        backing_audio_path=paths.out_backing,
        use_gpu=run.use_gpu,
        scale_pitch_classes=report.key_info.scale_pitch_classes,
        scale_segments=_scale_segments(report.key_segments),
        quantize=options.midi.quantize,
        game_model_size=options.midi.game_model_size,
        lyric_options=options.midi.lyric_options,
        step=main_step.sub(0.0, song_share),
    )
    report.key_info = estimate_key(meta["inst_chroma"], paths.main_mid)
    report.key_segments = estimate_key_segments(
        meta.get("inst_chroma_blocks"), report.key_info, pad_sec=report.pad_sec
    )
    run.checkpoint("main_midi")
    if report.duet_files:  # 兩位歌手的主唱各出一份；歌詞是整首歌的，不套用
        report.duet_midis += write_duet_lead_midi(
            paths,
            report.duet_files,
            report.pad_sec,
            run.temp_dir,
            dereverb,
            run.use_gpu,
            main_step.sub(song_share, 1.0),
            lambda: run.checkpoint("main_midi"),
            midi_tempo=report.bpm,
            scale_pitch_classes=report.key_info.scale_pitch_classes,
            scale_segments=_scale_segments(report.key_segments),
            quantize=options.midi.quantize,
            game_model_size=options.midi.game_model_size,
        )


def _make_backing_midi(paths, options, meta, report, dry_main, run):
    """和聲 MIDI：和主唱用同一組轉調區段與節奏對齊。一律用原始分軌（去混響會削掉和聲）。"""
    run.report("backing_midi")
    wait_unlocked(paths.backing_mid)
    report.backing_voices_used = transcribe_backing_vocal(
        paths.out_backing,
        paths.backing_mid,
        midi_tempo=report.bpm,
        backing_voices=options.midi.backing_voices,
        auto_voices=options.midi.auto_backing_voices,
        main_audio_path=dry_main,
        main_mid_path=paths.main_mid if options.run_main_midi else None,
        scale_pitch_classes=report.key_info.scale_pitch_classes,
        scale_segments=_scale_segments(report.key_segments),
        quantize=options.midi.quantize,
        use_gpu=run.use_gpu,
    )
    update_marker(paths, meta.get("source_id"), backing_voices=int(report.backing_voices_used or 0))
    run.checkpoint("backing_midi")
    if report.duet_files:
        report.duet_midis += write_duet_harmony_midi(
            report.duet_files,
            report.duet_midis,
            run.use_gpu,
            lambda: run.checkpoint("backing_midi"),
            midi_tempo=report.bpm,
            backing_voices=options.midi.backing_voices,
            auto_voices=options.midi.auto_backing_voices,
            scale_pitch_classes=report.key_info.scale_pitch_classes,
            scale_segments=_scale_segments(report.key_segments),
            quantize=options.midi.quantize,
        )


def _stems_and_midi(paths, options, run, meta, corrected):
    """輸出分軌和要做的 MIDI，回傳結果報告要用的 SongReport。"""
    source_id = meta.get("source_id")
    dereverb = options.dereverb if options.run_main_midi else None
    _analyse_for_midi(paths, meta, dereverb, run)

    # 決定 BPM 與前置空白。有留著的 MIDI 時空白也要和它一樣；重新分離後第一拍可能偵測得不同，不能重算
    kept = _kept_bpm(paths, options.run_main_midi, options.run_backing_midi)
    bpm, bpm_source = _song_tempo(meta["bpm_detected"], options.midi, corrected, kept)
    midi_lead_in = marked_midi_lead_in(paths)
    if kept is not None and midi_lead_in is not None:
        pad_sec = midi_lead_in
    else:
        pad_sec = compute_bar_padding(meta["first_downbeat_sec"], bpm)
    meta["bar_padding_sec"] = pad_sec
    save_meta(paths, meta)
    run.checkpoint("analyze_key")

    run.report("pad_stems")
    _write_stems(paths, source_id, pad_sec)
    duet_files = write_duet_outputs(paths, source_id, pad_sec, options.duet)
    dry_main = paths.out_main  # 已補好空白的原始分軌
    if dereverb is not None:
        dry_main = os.path.join(run.temp_dir, "dry_main_padded.wav")
        write_padded_wav(paths.dry_main, dry_main, pad_sec)
    run.checkpoint("pad_stems")

    key_info = estimate_key(meta["inst_chroma"])
    report = SongReport(
        bpm, bpm_source, key_info, pad_sec,
        key_segments=estimate_key_segments(meta.get("inst_chroma_blocks"), key_info, pad_sec=pad_sec),
        duet_files=duet_files,
    )
    if midi_lead_in != pad_sec:
        update_marker(paths, source_id, midi_lead_in_sec=None)  # 和 _write_stems 一樣：中斷時寧可沒有紀錄
    if options.run_main_midi:
        _make_main_midi(paths, options, meta, report, dry_main, dereverb, run)
    _save_key(paths, meta, report.key_info)
    if options.run_backing_midi:
        _make_backing_midi(paths, options, meta, report, dry_main, run)
    update_marker(paths, source_id, midi_lead_in_sec=pad_sec)
    return report


def _stems_only(paths, options, run, meta, corrected):
    """不做 MIDI：速度和調性照樣寫出來。只有工程檔需要格線，其他情況分軌維持原樣、不補空白。"""
    if not _tempo_known(meta):
        _detect_tempo(paths, meta, run)
    if not _chroma_known(meta):
        run.report("analyze_key")
        meta["inst_chroma"], meta["inst_chroma_blocks"] = analyze_harmonic_chroma_with_blocks(paths.raw_inst)
    bpm, bpm_source = resolve_midi_tempo(meta["bpm_detected"], options.midi.manual_bpm, corrected)
    pad_sec = 0.0
    if PROJECT_FORMATS.intersection(options.midi.export_formats or ()):
        pad_sec = meta["bar_padding_sec"] = compute_bar_padding(meta["first_downbeat_sec"], bpm)
    # 歌曲已經記下調性（做 MIDI 時加上主唱音符判斷的）就沿用
    marked_key = (load_marker(paths) or {}).get("key")
    key_info = parse_key(marked_key) or parse_key(meta.get("key")) or estimate_key(meta["inst_chroma"])
    key_segments = estimate_key_segments(meta.get("inst_chroma_blocks"), key_info, pad_sec=pad_sec)
    _save_key(paths, meta, key_info)
    run.checkpoint("analyze_key")

    run.report("pad_stems")
    _write_stems(paths, meta.get("source_id"), pad_sec)
    duet_files = write_duet_outputs(paths, meta.get("source_id"), pad_sec, options.duet)
    run.checkpoint("pad_stems")
    return SongReport(bpm, bpm_source, key_info, pad_sec, key_segments=key_segments, duet_files=duet_files)


def _produce_outputs(paths, options, run, reused_stems, badge=None):
    """從快取裡的原始分軌產出所有成品，回傳結果 dict。"""
    meta = _claim_output_dir(paths)
    corrected = corrected_bpm(paths, meta.get("source_id"))
    any_midi = options.run_main_midi or options.run_backing_midi
    make = _stems_and_midi if any_midi else _stems_only
    report = make(paths, options, run, meta, corrected)
    report.tempo_confidence = meta.get("tempo_confidence", 1.0)
    report.badge = badge or ("badge.reused_stems" if reused_stems else "badge.made" if any_midi else "badge.stems_only")
    report.video, report.video_failed = _make_video(
        paths, paths.video, paths.out_inst, report.pad_sec, options.keep_video, run,
    )

    # 不打包 ZIP，避免多佔一份硬碟空間
    run.report("export")
    summary_md, _ = write_exports_and_info(
        paths,
        paths.song_name,
        report,
        export_formats=options.midi.export_formats,
        lyric_options=options.midi.lyric_options,
        main_midi=options.run_main_midi,
        backing_midi=options.run_backing_midi,
    )
    run.checkpoint("export")
    _remember_bpm(paths, options.midi, meta)

    midi = {}
    if options.run_main_midi and os.path.exists(paths.main_mid):
        midi["main_vocal"] = paths.main_mid
    if options.run_backing_midi and os.path.exists(paths.backing_mid):
        midi["backing_vocal"] = paths.backing_mid
    return {
        "song": paths.song_name,
        "song_dir": paths.song_dir,
        "mode": "separate",
        "reused_stems": reused_stems,
        "summary_md": summary_md,
        "bpm": fmt_bpm(report.bpm),
        "key": in_each_language(lambda: report.key_info.label),
        "pad_sec": report.pad_sec,
        "backing_voices": report.backing_voices_used or 0,
        "stems": {"instrumental": paths.out_inst, "main_vocal": paths.out_main, "backing_vocal": paths.out_backing},
        "midi": midi,
        "preview": stem_tracks(paths, report.pad_sec),
    }


# ---------------------------------------------------------------------------
# 流程入口
# ---------------------------------------------------------------------------
@contextmanager
def _on_device(options, run):
    """決定這次用 GPU 還是 CPU，並套用使用者設的 GPU 上限。"""
    run.use_gpu, run.device_label = resolve_compute_device("auto" if options.use_gpu else "cpu")
    limit_pct = max(25, min(100, int(options.gpu_limit_pct or 100))) if run.use_gpu else 100
    with compute_device_context(run.use_gpu), gpu_throttle(limit_pct):
        yield


def _prepare_stems(options, run, check=None):
    """
    找出（或建立）這首歌的快取，需要時才重新分離三軌。回傳 (SongPaths, 是否沿用了快取的分軌)。
    快取在資料夾裡，所以換輸出資料夾、或改做 MMO，同一來源都會沿用同一份分軌。
    官方伴奏給的是連結時，只在真的要重新分離時才下載。
    check(paths)：一知道是哪首歌就呼叫，這次不能做的話由它丟出錯誤。
    """
    mode_info = resolve_sep_mode(options.sep_mode, options.custom_sep)
    inst_file, inst_url = options.inst_file, options.inst_url
    if inst_url:
        inst_source_id = probe_source(inst_url, None)[1]
    else:
        inst_source_id = probe_source(None, inst_file)[1] if inst_file else None
    run.report("probe_source")
    title, source_id = probe_source(options.url, options.source_file)
    run.checkpoint("probe_source")
    paths = resolve_song_paths(title, source_id, base_dir=options.output_dir)  # 同名不同來源會自動加流水編號
    if check is not None:
        check(paths)
    _name_song(paths, run)
    touch_last_used(paths)
    migrate_legacy_layout(paths)
    meta = load_meta(paths)
    if meta.get("source_id") is None:  # 新歌，或舊版沒有記來源的快取
        meta["source_id"] = source_id
        save_meta(paths, meta)

    stems_ready = bool(
        options.reuse_stem_cache
        and meta.get("sep_quality") == mode_info["quality_name"]
        and meta.get("inst_source_id") == inst_source_id
        and paths.has_raw_stems()
    )
    if not stems_ready:
        if inst_url:
            run.report("prepare_audio")
            inst_dir = os.path.join(run.temp_dir, "official_inst")
            os.makedirs(inst_dir, exist_ok=True)
            inst_file = prepare_source_wav(inst_url, None, inst_dir)
            run.checkpoint("prepare_audio")
        _separate_new_stems(paths, source_id, options, run, mode_info, inst_file, inst_source_id)
    return paths, stems_ready


def _open_saved_song(options, run, check=None):
    """要重做的歌這次寫到哪裡；不能寫（或 check(paths) 不同意）的話在碰任何檔案之前就丟出錯誤。"""
    home, target = redo_paths(options.song_name, options.song_dir, options.output_dir)
    if check is not None:
        check(target)
    _name_song(target, run)
    bring_up_to_date(home)
    touch_last_used(target)
    return target


def run_full_pipeline(options, run):
    """新來源（options.url 或 source_file）：分離，再產出分軌與 MIDI。"""
    with _on_device(options, run):
        paths, stems_ready = _prepare_stems(options, run, check=lambda paths: _check_tempo(paths, options))
        if options.duet is not None:
            karaoke_model = resolve_sep_mode(options.sep_mode, options.custom_sep)["stage2"]
            separate_duet(paths, options.duet, karaoke_model, run.temp_dir, run.use_gpu, run.progress)
            run.checkpoint("duet")
        return _produce_outputs(paths, options, run, reused_stems=stems_ready)


def run_midi_only_pipeline(options, run):
    """處理過的歌（options.song_name）：用快取的分軌重做。"""
    options = replace(options, keep_video=False)  # 影片只跟著新來源的工作或 MMO 做
    paths = _open_saved_song(options, run, check=lambda paths: _check_tempo(paths, options))
    options = replace(options, duet=duet_in_folder(paths))
    with _on_device(options, run):
        return _produce_outputs(paths, options, run, reused_stems=True, badge="badge.midi_only")


def run_mmo_pipeline(options, run):
    """
    Music Minus One：只混出 Inst + Backing 單一音檔，輸出資料夾不放 Main_Vocal 與 MIDI。
    分軌和「分離＋MIDI」共用資料夾裡的同一份快取：做過的歌不必再分離一次。
    """
    ext = options.mmo_format if options.mmo_format in MMO_FORMATS else "wav"
    gain_db = options.mmo_backing_gain_db
    with _on_device(options, run):
        if options.song_name is not None:
            paths, reused = _open_saved_song(options, run), True
        else:
            paths, reused = _prepare_stems(options, run)
        _claim_output_dir(paths)

        run.report("mix_mmo")
        os.makedirs(paths.song_dir, exist_ok=True)
        out_path = paths.mmo(ext)
        wait_unlocked(out_path)
        mix_mmo_audio(paths.raw_inst, paths.raw_backing, out_path, backing_gain_db=gain_db, audio_format=ext)
        run.checkpoint("mix_mmo")
        video, video_failed = _make_video(paths, paths.mmo_video, out_path, 0.0, options.keep_video, run)

        run.report("export")
        return {
            "song": paths.song_name,
            "song_dir": paths.song_dir,
            "mode": "mmo",
            "reused_stems": reused,
            "summary_md": in_each_language(lambda: _mmo_summary(paths, out_path, gain_db, video, video_failed)),
            "bpm": "",
            "key": {},
            "pad_sec": 0.0,
            "backing_voices": 0,
            "stems": {"mmo": out_path},
            "midi": {},
            "preview": mmo_tracks(paths, out_path),
        }


def _mmo_summary(paths, out_path, gain_db, video, video_failed):
    lines = [
        "### " + paths.song_name + tr("punct.parenthesized", value=tr("badge.mmo")),
        tr("summary.mmo_file", name=os.path.basename(out_path)),
        tr("summary.mmo_gain", gain=f"{gain_db:+.1f} dB" if abs(gain_db) >= 0.05 else "0 dB"),
    ]
    if video:
        lines.append(tr("summary.video_file", name=os.path.basename(video[0])))
    if video_failed:
        lines.append(tr("summary.video_failed"))
    return "\n".join(lines)

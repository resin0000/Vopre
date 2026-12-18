"""
Vopre 主程式：NiceGUI 介面與處理流程協調。

兩個入口共用同一段「產出」流程（_produce_outputs）：
- 新歌曲：讀取來源 → 三軌分離 → 產出
- 已處理的歌曲：直接用快取裡的原始分軌 → 產出

產出流程：去混響 → 拍點／調性分析 → 決定 BPM 與前置空白 → 輸出補好空白的分軌
          → 主唱 MIDI → 和聲 MIDI → 各格式匯出與打包

取消處理只在步驟之間生效（_checkpoint），不中斷進行中的運算。
"""
import runtime_env  # noqa: F401  # 必須最先載入：設定 CPU 執行緒上限

import asyncio
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from datetime import datetime
import json
import os
import shutil
import subprocess
import sys
import webbrowser
import tempfile
import threading
import time
import traceback

from nicegui import app, run, ui
from nicegui.native import find_open_port

from audio_sep import (
    analyze_harmonic_chroma_with_blocks,
    dereverb_stems_for_midi,
    prepare_source_wav,
    probe_source,
    separate_three_stems,
)
from beat_grid import (
    TEMPO_ANALYSIS_VERSION,
    bpm_hint,
    compute_bar_padding,
    detect_tempo_grid,
    tempo_alt_bpm,
    write_padded_wav,
)
from config import (
    APP_HOME,
    DEFAULT_EXPORT_FORMATS,
    DEVICE_PROFILE,
    DEVICE_STATUS_TEXT,
    GPU_NAME,
    ERROR_LOG_PATH,
    EXPORT_FORMAT_CHOICES,
    MODEL_DIR,
    compute_device_context,
    get_sep_mode_info,
    gpu_throttle,
    pick_default_sep_mode,
    resolve_compute_device,
)
from game_engine import pick_default_game_size
from i18n import LANGUAGES, language, set_language, tr
from lyric_mapping import LyricOptions
from update_check import DOWNLOAD_PAGE, REPO, check_for_update
from version import __version__
import model_download
from midi_transcribe import transcribe_backing_vocal, transcribe_main_vocal
from music_key import estimate_key, estimate_key_segments, format_key_modulations
from pack_export import build_cover_pack_zip, fmt_bpm, resolve_midi_tempo, write_exports_and_info
from progress_messages import PlayfulProgress, play_done_chime, report_stage
from song_cache import (
    SongPaths,
    delete_cached_song,
    format_bytes,
    get_song_disk_usage,
    get_total_cache_usage,
    list_cached_songs,
    load_meta,
    migrate_legacy_layout,
    resolve_song_paths,
    save_cached_audio,
    save_meta,
)


@dataclass
class MidiSettings:
    """介面上「MIDI 設定」與「匯出格式」的值。"""
    game_model_size: str
    auto_backing_voices: bool
    backing_voices: int
    manual_bpm: float
    quantize_strength: float
    export_formats: list
    quantize_mode: str = "smart"
    lyric_options: object = None


GPU_LIMIT_PCT = 80  # 有 GPU 就用 GPU；CPU 上限見 runtime_env


class PipelineCancelled(Exception):
    """使用者按了取消；參數是剛完成的步驟名稱。"""


def _checkpoint(cancel_event, finished_step):
    if cancel_event.is_set():
        raise PipelineCancelled(finished_step)


# ---------------------------------------------------------------------------
# 錯誤處理
# ---------------------------------------------------------------------------
def _report_error(task_name):
    """完整錯誤紀錄印在主控台並附加到 outputs/error_log.txt，回傳介面要顯示的簡短訊息。"""
    detail = traceback.format_exc()
    print(detail)
    try:
        with open(ERROR_LOG_PATH, "a", encoding="utf-8") as f:
            f.write(f"===== {datetime.now():%Y-%m-%d %H:%M:%S}｜{task_name} =====\n{detail}\n")
    except OSError:
        pass
    last_line = detail.strip().splitlines()[-1]
    title = tr("**{task}發生錯誤**", task=tr(task_name))
    return f"{title}\n\n`{last_line}`\n\n{tr('完整錯誤紀錄：')}`{ERROR_LOG_PATH}`"


# ---------------------------------------------------------------------------
# 處理步驟
# ---------------------------------------------------------------------------
def _separate_new_stems(paths, source_id, url, uploaded_audio, use_gpu, device_label, temp_dir, progress, sep_mode,
                        cancel_event):
    """下載／轉檔並重新分離三軌；舊的去混響與分析結果一併作廢。"""
    mode_info = get_sep_mode_info(sep_mode)
    meta = {"source_id": source_id, "sep_quality": None}  # 分離到一半失敗時，下次會重新分離
    save_meta(paths, meta)
    for ext in (".flac", ".wav"):
        stale = os.path.join(paths.cache_dir, f"02_Main_Vocal_dry{ext}")
        if os.path.exists(stale):
            os.remove(stale)

    report_stage(progress, 0.05, "prepare_audio")
    source_wav = prepare_source_wav(url, uploaded_audio, temp_dir)
    _checkpoint(cancel_event, "讀取來源")
    separate_three_stems(
        source_wav, temp_dir, paths,
        use_gpu=use_gpu, device_label=device_label, progress=progress, sep_mode=sep_mode,
    )

    meta["sep_quality"] = mode_info["quality_name"]
    save_meta(paths, meta)
    _checkpoint(cancel_event, "三軌分離")


def _make_dry_stems(paths, temp_dir):
    """主唱去混響（只給轉 MIDI 用），結果以無損 FLAC 存進快取。和聲不做：去混響會把和聲當殘響削掉。"""
    dry_main, = dereverb_stems_for_midi([paths.raw_main], temp_dir)
    save_cached_audio(dry_main, paths.dry_main_target)


def _produce_outputs(paths, settings, use_gpu, temp_dir, progress, mode_badge, cancel_event):
    """從快取裡的原始分軌產出所有成品，回傳結果 dict（介面摘要、輸出路徑與重點數值）。"""
    meta = load_meta(paths)

    # 1. 只跟原始分軌有關的分析：算過就記在 meta.json，下次重做 MIDI 直接沿用
    with ThreadPoolExecutor(max_workers=1) as pool:
        chroma_job = None
        if meta.get("inst_chroma") is None or meta.get("inst_chroma_blocks") is None:
            chroma_job = pool.submit(analyze_harmonic_chroma_with_blocks, paths.raw_inst)  # 純 CPU，和去混響同時跑
        if not paths.has_dry_stems():
            report_stage(progress, 0.60, "dereverb")
            _make_dry_stems(paths, temp_dir)
            _checkpoint(cancel_event, "人聲去混響")
        if meta.get("tempo_analysis_version") != TEMPO_ANALYSIS_VERSION:
            report_stage(progress, 0.66, "beat_grid")
            grid = detect_tempo_grid([paths.raw_inst, paths.raw_main, paths.raw_backing], use_gpu=use_gpu)
            meta["bpm_detected"] = grid.bpm
            meta["first_downbeat_sec"] = grid.first_downbeat_sec
            meta["tempo_confidence"] = grid.confidence
            meta["tempo_analysis_version"] = TEMPO_ANALYSIS_VERSION
        if chroma_job is not None:
            report_stage(progress, 0.70, "analyze_key")
            meta["inst_chroma"], meta["inst_chroma_blocks"] = chroma_job.result()

    # 2. 決定 BPM 與前置空白，輸出補好空白的分軌
    bpm, bpm_source = resolve_midi_tempo(meta["bpm_detected"], settings.manual_bpm)
    pad_sec = compute_bar_padding(meta["first_downbeat_sec"], bpm)
    meta["bar_padding_sec"] = pad_sec
    save_meta(paths, meta)
    _checkpoint(cancel_event, "拍點與調性")

    report_stage(progress, 0.72, "pad_stems")
    for raw, out in ((paths.raw_inst, paths.out_inst), (paths.raw_main, paths.out_main), (paths.raw_backing, paths.out_backing)):
        write_padded_wav(raw, out, pad_sec)
    dry_main = os.path.join(temp_dir, "dry_main_padded.wav")
    backing_wav = os.path.join(temp_dir, "backing_midi_padded.wav")
    write_padded_wav(paths.dry_main, dry_main, pad_sec)
    write_padded_wav(paths.raw_backing, backing_wav, pad_sec)
    _checkpoint(cancel_event, "分軌對齊")

    # 3. 主唱 MIDI（先用伴奏估全曲調性與轉調區段，讓轉譜在半音間優先選該段調內音）
    report_stage(progress, 0.76, "main_midi")
    prelim_key = estimate_key(meta["inst_chroma"])
    prelim_mod_segs = estimate_key_segments(meta.get("inst_chroma_blocks"), prelim_key, pad_sec=pad_sec)
    prelim_scale_segs = [(s, e, k.scale_pitch_classes) for s, e, k in prelim_mod_segs]
    overlap_warnings, f0_curve = transcribe_main_vocal(
        dry_main,
        paths.main_mid,
        midi_tempo=bpm,
        backing_audio_path=backing_wav,
        use_gpu=use_gpu,
        scale_pitch_classes=prelim_key.scale_pitch_classes,
        scale_segments=prelim_scale_segs,
        quantize_strength=settings.quantize_strength,
        quantize_mode=settings.quantize_mode,
        game_model_size=settings.game_model_size,
        return_f0_curve=True,
        lyric_options=settings.lyric_options,
    )
    key_info = estimate_key(meta["inst_chroma"], paths.main_mid)  # 再結合主唱音符確認一次
    final_mod_segs = estimate_key_segments(meta.get("inst_chroma_blocks"), key_info, pad_sec=pad_sec)
    final_scale_segs = [(s, e, k.scale_pitch_classes) for s, e, k in final_mod_segs]
    meta["key"] = key_info.label
    save_meta(paths, meta)
    _checkpoint(cancel_event, "主唱轉譜")

    # 4. 和聲 MIDI（共用相同的轉調區段與節奏對齊強度）
    report_stage(progress, 0.86, "backing_midi")
    used_voices = transcribe_backing_vocal(
        backing_wav,
        paths.backing_mid,
        midi_tempo=bpm,
        backing_voices=settings.backing_voices,
        auto_voices=settings.auto_backing_voices,
        main_audio_path=dry_main,
        main_mid_path=paths.main_mid,
        scale_pitch_classes=key_info.scale_pitch_classes,
        scale_segments=final_scale_segs,
        quantize_strength=settings.quantize_strength,
        quantize_mode=settings.quantize_mode,
        use_gpu=use_gpu,
    )
    _checkpoint(cancel_event, "和聲轉譜")

    # 5. 匯出專案檔與歌曲資訊（ZIP 改為點擊下載時才打包，不佔用額外磁碟空間）
    report_stage(progress, 0.95, "pack_zip")
    summary_md, dawproject_path = write_exports_and_info(
        paths,
        paths.song_name,
        bpm=bpm,
        bpm_source=bpm_source,
        bpm_hint=bpm_hint(bpm, meta.get("tempo_confidence", 1.0)),
        key_info=key_info,
        pad_sec=pad_sec,
        mode_badge=mode_badge,
        overlap_warnings=overlap_warnings,
        export_formats=settings.export_formats,
        backing_voices_used=used_voices,
        key_modulations=format_key_modulations(final_mod_segs),
        f0_curve=f0_curve,
        synth_language=(
            settings.lyric_options.language
            if settings.lyric_options and getattr(settings.lyric_options, "enabled", False)
            else "ja"
        ),
    )
    if cancel_event.is_set():  # 匯出途中按了取消：不交付結果
        raise PipelineCancelled("DAW 打包")
    return {
        "song": paths.song_name,
        "song_dir": paths.song_dir,
        "badge": mode_badge,
        "summary": summary_md,
        "export_formats": list(settings.export_formats),
        "dawproject": dawproject_path,
        "bpm": fmt_bpm(bpm),
        "bpm_value": float(bpm),
        "alt_tempo": tempo_alt_bpm(bpm),
        "key": key_info.label,
        "pad_sec": pad_sec,
        "voices": used_voices,
        "stems": [paths.out_inst, paths.out_main, paths.out_backing],
    }


# ---------------------------------------------------------------------------
# 兩條流程（在背景執行緒執行）
# ---------------------------------------------------------------------------
def run_full_pipeline(url, uploaded_audio, sep_mode, reuse_stem_cache, settings, temp_dir, progress, cancel_event):
    use_gpu, device_label = resolve_compute_device()
    mode_info = get_sep_mode_info(sep_mode)
    with compute_device_context(use_gpu), gpu_throttle(GPU_LIMIT_PCT if use_gpu else 100):
        report_stage(progress, 0.02, "probe_source")
        title, source_id = probe_source(url, uploaded_audio)
        _checkpoint(cancel_event, "讀取來源")
        paths = resolve_song_paths(title, source_id)  # 同名不同來源會自動加流水編號
        os.makedirs(paths.song_dir, exist_ok=True)
        migrate_legacy_layout(paths)
        if not load_meta(paths):
            save_meta(paths, {"source_id": source_id})

        meta = load_meta(paths)
        stems_ready = (
            reuse_stem_cache
            and meta.get("sep_quality") == mode_info["quality_name"]
            and paths.has_raw_stems()
        )
        if not stems_ready:
            _separate_new_stems(
                paths, source_id, url, uploaded_audio, use_gpu, device_label, temp_dir, progress,
                sep_mode=sep_mode, cancel_event=cancel_event,
            )

        return _produce_outputs(
            paths, settings, use_gpu, temp_dir, progress,
            mode_badge=tr("沿用分離快取" if stems_ready else "製備完成"), cancel_event=cancel_event,
        )


def run_midi_only_pipeline(song_name, settings, temp_dir, progress, cancel_event):
    paths = SongPaths(song_name)
    migrate_legacy_layout(paths)
    if not paths.has_raw_stems():
        raise FileNotFoundError(tr("找不到該曲目的分軌音檔，請重新執行完整流程"))

    use_gpu, _ = resolve_compute_device()
    with compute_device_context(use_gpu), gpu_throttle(GPU_LIMIT_PCT if use_gpu else 100):
        return _produce_outputs(
            paths, settings, use_gpu, temp_dir, progress, mode_badge=tr("只重做 MIDI"), cancel_event=cancel_event,
        )


# ---------------------------------------------------------------------------
# 處理任務狀態與待處理佇列（全應用唯一；介面用計時器讀取，重新整理頁面也不會遺失）
# ---------------------------------------------------------------------------
class Job:
    def __init__(self):
        self.lock = asyncio.Lock()  # 單一排隊名額：兩條流程與模型下載共用，避免搶 GPU
        self.cancel_event = threading.Event()
        self.run_id = 0
        self.phase = "idle"  # idle | running | done | cancelled | error
        self.progress = 0.0
        self.started = 0.0
        self.desc = ""
        self.current_label = ""
        self.result = None
        self.message = ""  # 取消說明或錯誤摘要
        self.stem_urls = []
        self.temp_dir = None
        self.queue = []
        self.queue_rev = 0
        self._next_qid = 0
        self._worker_task = None

    def update(self, value, desc):
        self.progress = value
        self.desc = desc or ""

    def next_qid(self):
        self._next_qid += 1
        return self._next_qid


job = Job()


async def _run_one_job(item):
    job.cancel_event.clear()
    job.run_id += 1
    job.started = time.monotonic()
    job.current_label = item["label"]
    job.phase, job.progress, job.desc = "running", 0.0, tr("正在準備...")
    job.result, job.message, job.stem_urls = None, "", []
    job.temp_dir = tempfile.mkdtemp()

    def work():
        with PlayfulProgress(job.update) as progress:
            return item["pipeline"](*item["args"], job.temp_dir, progress, job.cancel_event)

    try:
        result = await run.io_bound(work)
        if result is None:  # 程式正在關閉
            return
        job.stem_urls = [
            app.add_media_file(local_file=path, url_path=f"/stems/{os.getpid()}-{job.run_id}/{i}.wav")
            for i, path in enumerate(result["stems"])
        ]
        job.result, job.progress, job.phase = result, 1.0, "done"
        if not job.queue:
            play_done_chime()
    except PipelineCancelled as exc:
        job.message = tr("已於「{step}」步驟完成後停止；未產生素材包，已完成的分軌快取會保留。", step=tr(str(exc)))
        job.phase = "cancelled"
    except Exception:
        job.message = _report_error(item["task_name"])
        job.phase = "error"
    finally:
        job.current_label = ""
        shutil.rmtree(job.temp_dir, ignore_errors=True)


async def _drain_queue():
    async with job.lock:
        while job.queue:
            item = job.queue.pop(0)
            job.queue_rev += 1
            await _run_one_job(item)
            if job.phase == "cancelled":
                clear_queue()
                break  # 取消目前歌曲時一併清空剩餘佇列，避免之後意外續跑


def enqueue_job(label, task_name, pipeline, *args):
    """加入處理佇列；目前閒置時立即啟動，忙碌時排隊等待。回傳 True 代表已排入佇列而非立即開始。"""
    was_busy = job.lock.locked() or (job._worker_task is not None and not job._worker_task.done())
    job.queue.append({
        "id": job.next_qid(),
        "label": label,
        "task_name": task_name,
        "pipeline": pipeline,
        "args": args,
    })
    job.queue_rev += 1
    if not was_busy:
        job._worker_task = asyncio.create_task(_drain_queue())
        return False
    return True


def remove_queued_job(qid):
    before = len(job.queue)
    job.queue = [item for item in job.queue if item["id"] != qid]
    if len(job.queue) != before:
        job.queue_rev += 1


def clear_queue():
    if job.queue:
        job.queue.clear()
        job.queue_rev += 1


def _open_folder(path):
    """在系統檔案管理員中開啟資料夾。"""
    if not path or not os.path.isdir(path):
        return False
    try:
        if sys.platform == "win32":
            os.startfile(path)
        elif sys.platform == "darwin":
            subprocess.Popen(["open", path])
        else:
            subprocess.Popen(["xdg-open", path])
        return True
    except OSError:
        return False


# ---------------------------------------------------------------------------
# 介面
# ---------------------------------------------------------------------------
CODE_DIR = os.path.dirname(os.path.abspath(__file__))
ROOT_DIR = os.path.dirname(CODE_DIR)
FAVICON_PATH = os.path.join(ROOT_DIR, "assets", "favicon.ico")
UI_SETTINGS_PATH = os.path.join(APP_HOME, "ui_settings.json")
UPLOAD_ROOT = tempfile.mkdtemp(prefix="vopre_upload_")

# (晶片名稱, 進度低於此值時屬於這一步)
STEPS = [("三軌分離", 0.60), ("人聲去混響", 0.66), ("拍點與調性", 0.76),
         ("主唱轉譜", 0.86), ("和聲轉譜", 0.95), ("DAW 打包", 1.01)]
REPO_URL = f"https://github.com/{REPO}"
STEM_NAMES = ("伴奏軌 Instrumental", "主唱軌 Main Vocal", "和聲軌 Harmony")


def _read_text(*parts):
    with open(os.path.join(*parts), encoding="utf-8") as f:
        return f.read()


def _load_dark_mode():
    try:
        with open(UI_SETTINGS_PATH, encoding="utf-8") as f:
            return json.load(f).get("theme") == "dark"
    except (OSError, ValueError, AttributeError):
        return False


def _save_dark_mode(dark):
    try:
        with open(UI_SETTINGS_PATH, "w", encoding="utf-8") as f:
            json.dump({"theme": "dark" if dark else "light"}, f)
    except OSError:
        pass


def _section(title):
    ui.label(title).classes("ec-section-label")


def _field_label(text):
    return ui.label(text).classes("ec-field-label")


class CardRadio:
    """卡片式單選（支援鍵盤 Tab／Enter／空白鍵）。"""

    def __init__(self, options, value, columns, on_select=None):
        self.value = value
        self._on_select = on_select
        self.on_change = None  # 選取改變時更新說明文字
        self._cards = {}
        self._tags = {}
        with ui.grid(columns=columns).classes("w-full gap-2"):
            for key, title in options:
                card = ui.column().classes("ec-choice-card items-center gap-0").props('tabindex="0" role="radio"')
                with card:
                    ui.label(title).classes("ec-choice-title")
                    self._tags[key] = ui.label(tr("需下載")).classes("ec-choice-tag ec-accent-text")
                for event in ("click", "keydown.enter", "keydown.space.prevent"):
                    card.on(event, lambda _, k=key: self.click(k))
                self._cards[key] = card
        self.select(value)

    async def click(self, key):
        previous = self.value
        self.select(key)
        if self._on_select:
            await self._on_select(self, previous)

    def mark_missing(self, is_missing):
        for key, tag in self._tags.items():
            tag.set_visibility(is_missing(key))

    def select(self, value):
        self.value = value
        for key, card in self._cards.items():
            selected = key == value
            card.classes(add="is-selected" if selected else "", remove="" if selected else "is-selected")
            card.props(f'aria-checked={"true" if selected else "false"}')
        if self.on_change:
            self.on_change(value)


@ui.page("/")
def index_page():
    ui.add_css(_read_text(ROOT_DIR, "assets", "ui_theme.css"))
    ui.colors(primary="#2563EB", secondary="#0F172A", accent="#C2410C")
    dark = ui.dark_mode(value=_load_dark_mode())
    upload = {"path": None}

    with ui.row().classes("w-full items-center justify-between px-1"):
        ui.label(tr("翻唱製作用人聲分軌與人聲 MIDI 工作站")).classes("text-xs font-medium opacity-70")
        with ui.row().classes("items-center gap-2 no-wrap"):
            update_btn = ui.button(color=None, on_click=lambda: webbrowser.open(DOWNLOAD_PAGE)).props("flat dense no-caps").classes("ec-update-btn px-3 py-1 text-xs")
            update_btn.set_visibility(False)
            with ui.dialog() as about, ui.card().classes("ec-card w-96 p-4 gap-2"):
                ui.label(f"Vopre v{__version__}").classes("text-base font-bold")
                ui.label(tr("作者：resin0000")).classes("text-sm")
                ui.label(tr("開源軟體，採用 GPL-3.0 授權。")).classes("text-sm")
                ui.label(tr("AI 模型與第三方元件依各自作者的條款。")).classes("text-sm opacity-70")
                for label, url in ((tr("原始碼"), REPO_URL), (tr("模型與第三方元件"), f"{REPO_URL}/blob/HEAD/THIRD_PARTY_NOTICES.md")):
                    ui.button(label, icon="open_in_new", color=None, on_click=lambda u=url: webbrowser.open(u)).props("flat no-caps").classes("ec-btn-secondary w-full")
                with ui.row().classes("w-full justify-end"):
                    ui.button(tr("關閉"), color=None, on_click=about.close).props("unelevated no-caps").classes("ec-btn-primary ec-dialog-btn")
            version_btn = ui.button(f"v{__version__}", icon="info", color=None, on_click=about.open).props("flat dense no-caps").classes("text-xs font-bold opacity-70")
            version_btn.tooltip(tr("關於 Vopre"))
            language_select = ui.select(LANGUAGES, value=language()).props("dense borderless options-dense").classes("text-xs")
            theme_btn = ui.button(color=None).props("flat dense no-caps").classes("ec-btn-secondary px-3 py-1 text-xs")

    def change_language(event):
        # 處理中也能換：任務在背景跑，重新載入的頁面會接回進度
        set_language(event.value)
        ui.navigate.reload()

    language_select.on_value_change(change_language)

    async def show_update():
        latest = await run.io_bound(check_for_update, __version__)
        if latest:
            update_btn.text = tr("有新版本 v{version}", version=latest)
            update_btn.set_visibility(True)

    ui.timer(0.5, show_update, once=True)

    def refresh_theme_button():
        theme_btn.text = tr("淺色模式" if dark.value else "深色模式")
        theme_btn.props(f'icon={"light_mode" if dark.value else "dark_mode"}')

    def toggle_theme():
        dark.value = not dark.value
        refresh_theme_button()
        _save_dark_mode(dark.value)

    theme_btn.on_click(toggle_theme)
    refresh_theme_button()

    header = _read_text(CODE_DIR, "templates", "header.html")
    for text in ("人聲分軌與人聲 MIDI（不含樂器分軌；產出僅供參考）", "硬體狀態：", "伴奏軌 Instrumental", "主唱 + MIDI", "和聲聲部 Harmony"):
        header = header.replace(text, tr(text))
    header = header.replace("__DEVICE_STATUS__", tr(DEVICE_STATUS_TEXT, name=GPU_NAME))
    ui.html(header, sanitize=False).classes("w-full")

    with ui.grid(columns=12).classes("w-full gap-3 items-stretch"):
        # ===================== 左欄：來源 =====================
        with ui.column().classes("col-span-12 md:col-span-4 gap-2"):
            with ui.card().classes("ec-card w-full p-3 gap-2 flex-grow"):
                with ui.tabs().classes("ec-tabs w-full").props("dense no-caps indicator-color=transparent") as tabs:
                    ui.tab("new", label=tr("新歌曲"), icon="library_music")
                    ui.tab("cached", label=tr("已處理的歌曲"), icon="history")

                with ui.element("div").classes("ec-panels w-full") as panels:
                    with ui.column().classes("ec-panel ec-panel-new w-full gap-2 pt-2"):
                        _field_label(tr("YouTube 連結"))
                        url_input = ui.input(placeholder="https://www.youtube.com/watch?v=...") \
                            .props("outlined dense clearable").classes("w-full")

                        _field_label(tr("或上傳本機音檔（WAV / FLAC / MP3）"))
                        uploader = ui.upload(label=tr("拖放或點擊選擇音檔"), auto_upload=True, max_files=1) \
                            .props("flat bordered accept=.wav,.flac,.mp3,.m4a color=grey-8").classes("w-full")
                        with ui.row().classes("w-full items-center justify-between no-wrap"):
                            upload_label = ui.label(tr("尚未選擇本機音檔")).classes("ec-mono text-xs opacity-70 truncate")
                            clear_upload_btn = ui.button(tr("移除")).props("flat dense no-caps size=sm")
                        clear_upload_btn.set_visibility(False)

                        reuse_in = ui.checkbox(tr("沿用上次的分軌"), value=True).props("dense")

                    with ui.column().classes("ec-panel ec-panel-cached w-full gap-2 pt-2"):
                        songs = list_cached_songs()
                        song_select = ui.select(songs, value=songs[0] if songs else None, label=tr("選擇曲目")) \
                            .props("outlined dense").classes("w-full")
                        cache_size_label = ui.label().classes("ec-mono text-xs opacity-70")
                        with ui.row().classes("w-full gap-1.5 no-wrap"):
                            refresh_btn = ui.button(tr("重新整理"), icon="refresh", color=None) \
                                .props("flat dense no-caps").classes("ec-btn-secondary flex-1 text-xs")
                            open_cached_btn = ui.button(tr("開啟資料夾"), icon="folder_open", color=None) \
                                .props("flat dense no-caps").classes("ec-btn-secondary flex-1 text-xs")
                            delete_cached_btn = ui.button(tr("刪除快取"), icon="delete_outline", color=None) \
                                .props("flat dense no-caps").classes("ec-btn-danger-outline flex-1 text-xs")
                        ui.label(tr("不重新分軌，只重做 MIDI")).classes("ec-hint")

                def show_panel(event):
                    cached = event.value == "cached"
                    for element in (tabs, panels):
                        element.classes(add="is-cached" if cached else "", remove="" if cached else "is-cached")

                tabs.on_value_change(show_panel)
                tabs.value = "new"

                with ui.column().classes("ec-subcard w-full px-3 py-2 gap-1"):
                    _section(tr("匯出格式"))
                    ui.label(tr("不勾選也可以：仍會輸出分軌音檔與 MIDI")).classes("ec-hint")
                    format_boxes = {
                        key: ui.checkbox(tr(label), value=key in DEFAULT_EXPORT_FORMATS).props("dense").classes("text-xs")
                        for label, key in EXPORT_FORMAT_CHOICES
                    }

                run_all_btn = ui.button(tr("開始處理"), icon="play_arrow", color=None) \
                    .props("unelevated no-caps").classes("ec-btn-primary w-full")
                rerun_btn = ui.button(tr("只重做 MIDI"), icon="auto_fix_high", color=None) \
                    .props("unelevated no-caps").classes("ec-btn-primary w-full")
                run_all_btn.bind_visibility_from(tabs, "value", backward=lambda tab: tab != "cached")
                rerun_btn.bind_visibility_from(tabs, "value", backward=lambda tab: tab == "cached")

        # ===================== 中欄：參數 =====================
        with ui.column().classes("col-span-12 md:col-span-4 gap-2"):
            with ui.card().classes("ec-card w-full p-3 gap-2 flex-grow"):
                _field_label(tr("分軌品質"))
                sep_radio = CardRadio(
                    [("fast", tr("輕量")), ("balanced", tr("平衡")), ("quality", tr("最高精度"))],
                    pick_default_sep_mode(MODEL_DIR),
                    columns=3,
                    on_select=lambda radio, previous: on_model_pick(radio, previous),
                )
                sep_hint = ui.label().classes("ec-hint ec-sep-hint")
                quality_hint = tr("BS-RoFormer 頂規分離（約 0.8 GB）；和聲最飽滿，速度較慢且顯卡加速僅限 NVIDIA。")
                if DEVICE_PROFILE.backend == "dml":
                    quality_hint = quality_hint + " " + tr("（目前為 DirectML 環境，選此項將改用 CPU 運算）")
                sep_hints = {
                    "fast": tr("速度最快、體積小（約 120 MB）；全顯卡皆可 ONNX 加速，適合做純伴奏或快速試聽。"),
                    "balanced": tr("推薦平衡方案（約 120 MB）；純 ONNX 頂規主唱，不需 CUDA、全顯卡皆可加速。"),
                    "quality": quality_hint,
                }
                sep_radio.on_change = lambda key: sep_hint.set_text(sep_hints[key])
                sep_radio.on_change(sep_radio.value)
                _section(tr("人聲 MIDI 設定"))
                _field_label(tr("主唱辨識"))
                game_radio = CardRadio(
                    [("small", tr("快速")), ("medium", tr("標準")), ("large", tr("精細"))],
                    pick_default_game_size(MODEL_DIR), columns=3,
                    on_select=lambda radio, previous: on_model_pick(radio, previous),
                )

                with ui.column().classes("ec-subcard w-full px-3 py-2 gap-1"):
                    auto_backing_in = ui.switch(tr("自動判斷和聲聲部"), value=True).props("dense").classes("text-xs font-bold")
                    with ui.row().classes("w-full items-center justify-between"):
                        _field_label(tr("和聲聲部（0 = 關閉）"))
                        voices_label = ui.label().classes("ec-mono text-xs font-bold")
                    backing_in = ui.slider(min=0, max=4, step=1, value=1).props("snap markers")
                    backing_in.bind_enabled_from(auto_backing_in, "value", backward=lambda auto: not auto)

                    def refresh_voices_label():
                        voices_label.text = tr("自動中") if auto_backing_in.value else f"{int(backing_in.value)}"

                    auto_backing_in.on_value_change(refresh_voices_label)
                    backing_in.on_value_change(refresh_voices_label)
                    refresh_voices_label()

                bpm_in = ui.number(tr("BPM（0 = 自動）"), value=0, min=0, max=400, precision=2, step=0.01) \
                    .props("outlined dense").classes("w-full")

                with ui.column().classes("ec-subcard w-full px-3 py-2 gap-1"):
                    with ui.row().classes("w-full items-center justify-between"):
                        _field_label(tr("節奏對齊（建議 0.3）"))
                        quant_label = ui.label().classes("ec-mono ec-accent-text text-xs font-bold")
                    quant_in = ui.slider(min=0.0, max=0.8, step=0.1, value=0.0).props("snap")
                    quant_label.bind_text_from(quant_in, "value", backward=lambda v: f"{v:.1f}" if v else tr("0 · 關閉"))
                    quant_mode_in = ui.toggle(
                        {"smart": tr("智慧樂譜"), "soft": tr("柔順")},
                        value="smart",
                    ).props("dense no-caps spread unelevated size=sm").classes("w-full text-xs")
                    quant_mode_in.bind_enabled_from(quant_in, "value", backward=lambda v: bool(v and v > 0))

                with ui.expansion(tr("歌詞對齊（選配）"), icon="lyrics").classes("ec-subcard w-full text-xs") as lyric_exp:
                    with ui.column().classes("w-full gap-1.5 pt-1"):
                        lyric_enabled_in = ui.switch(tr("自動辨識並對齊歌詞"), value=False).props("dense").classes("text-xs font-bold")
                        with ui.column().classes("w-full gap-1.5") as lyric_body:
                            lyric_lang_in = ui.toggle({"ja": tr("日文"), "zh": tr("中文")}, value="ja") \
                                .props("dense no-caps spread unelevated size=sm").classes("w-full text-xs")
                            lyric_mode_in = ui.toggle(
                                {"auto": tr("假名／漢字"), "phonetic": tr("羅馬字／拼音")},
                                value="auto",
                            ).props("dense no-caps spread unelevated size=sm").classes("w-full text-xs")
                            lyric_ref_in = ui.textarea(
                                tr("參考歌詞（可留空）"),
                                placeholder=tr("貼上歌詞可提高字詞與漢字準確率"),
                            ).props("outlined dense rows=3").classes("w-full text-xs")
                        lyric_body.bind_visibility_from(lyric_enabled_in, "value")

        # ===================== 右欄：進度與結果 =====================
        with ui.column().classes("col-span-12 md:col-span-4 gap-2"):
            with ui.card().classes("ec-card w-full p-3 gap-2 flex-grow"):
                with ui.row().classes("w-full items-center justify-between"):
                    _section(tr("處理結果"))
                    status_pill = ui.label().classes("ec-mono ec-step-chip font-bold")

                with ui.column().classes("w-full py-8 items-center text-center gap-2") as idle_box:
                    ui.icon("graphic_eq", size="42px").classes("ec-accent-text")
                    ui.label(tr("尚未處理歌曲")).classes("text-lg font-extrabold")
                    ui.label(tr("貼上連結或上傳音檔即可開始")).classes("ec-hint")

                with ui.column().classes("w-full gap-2") as progress_box:
                    with ui.column().classes("ec-subcard ec-quip w-full items-center justify-center text-center"):
                        message_label = ui.label().classes("ec-quip-text")
                    with ui.row().classes("w-full items-end justify-between mt-3 no-wrap"):
                        elapsed_label = ui.label().classes("text-xs font-bold opacity-70")
                        pct_label = ui.label().classes("ec-mono ec-accent-text text-2xl font-extrabold leading-none")
                    progress_bar = ui.linear_progress(value=0, show_value=False).props("rounded size=10px")
                    with ui.grid(columns=3).classes("w-full gap-1.5"):
                        chips = [ui.label(tr(name)).classes("ec-step-chip text-center") for name, _ in STEPS]
                    cancel_notice = ui.label(tr("正在取消，將在目前步驟完成後停止")).classes("text-xs font-bold") \
                        .style("color: var(--ec-warn)")
                    cancel_btn = ui.button(tr("取消處理"), icon="stop_circle", color=None) \
                        .props("outline no-caps").classes("ec-btn-danger-outline w-full")
                    with ui.column().classes("ec-subcard w-full px-3 py-2 gap-1") as queue_box:
                        queue_header = ui.label().classes("text-xs font-bold")
                        queue_list = ui.column().classes("w-full gap-1")
                    queue_box.set_visibility(False)

                with ui.column().classes("ec-subcard w-full p-4 gap-1") as cancelled_box:
                    ui.label(tr("已取消處理")).classes("text-sm font-bold")
                    cancelled_label = ui.label().classes("text-xs opacity-80")

                with ui.column().classes("ec-subcard w-full p-4") as error_box:
                    error_md = ui.markdown().classes("ec-summary w-full")

                with ui.column().classes("w-full gap-2") as result_box:
                    result_title = ui.label().classes("text-sm font-extrabold break-all")
                    kpis = {}
                    with ui.grid(columns=4).classes("w-full gap-1.5"):
                        for name in ("BPM", "KEY", "PAD", "和聲"):
                            with ui.column().classes("ec-kpi p-1.5 gap-0 min-w-0"):
                                ui.label(tr(name)).classes("ec-kpi-label")
                                kpis[name] = ui.label().classes("ec-kpi-val w-full")
                    alt_bpm_btn = ui.button(color=None, icon="speed") \
                        .props("flat dense no-caps").classes("ec-btn-secondary w-full text-xs")
                    alt_bpm_btn.set_visibility(False)
                    summary_md = ui.markdown().classes("ec-summary w-full")
                    _section(tr("三軌試聽 · 同步切換"))
                    players = ui.column().classes("w-full gap-1")
                    with ui.row().classes("w-full gap-2 no-wrap"):
                        open_result_btn = ui.button(tr("開啟資料夾"), icon="folder_open", color=None) \
                            .props("unelevated no-caps").classes("ec-btn-primary flex-1")
                        download_btn = ui.button(tr("下載素材包 (.zip)"), icon="download", color=None) \
                            .props("flat no-caps").classes("ec-btn-secondary flex-1")
                    dawproject_btn = ui.button(tr("下載 .dawproject"), icon="download", color=None) \
                        .props("flat dense no-caps").classes("ec-btn-secondary w-full text-xs")
                    dawproject_btn.set_visibility(False)

    # ---------------- 模型下載 ----------------
    with ui.dialog().props("persistent") as dialog, ui.card().classes("ec-card w-96 p-4 gap-3"):
        dialog_title = ui.label().classes("text-base font-bold")
        dialog_text = ui.label().classes("text-sm")
        dialog_bar = ui.linear_progress(value=0, show_value=False).props("rounded size=10px")
        with ui.row().classes("w-full justify-end gap-2"):
            dialog_cancel = ui.button(tr("取消"), color=None).props("flat no-caps").classes("ec-btn-secondary ec-dialog-btn")
            dialog_ok = ui.button(tr("安裝"), color=None).props("unelevated no-caps").classes("ec-btn-primary ec-dialog-btn")
    download = {"files": [], "running": False, "cancel": threading.Event(), "done": (0, 0), "revert": None}

    def refresh_model_tags():
        sep_radio.mark_missing(lambda key: bool(model_download.missing_files(sep_mode=key)))
        game_radio.mark_missing(lambda key: bool(model_download.missing_files(game_size=key)))

    def revert_radio_if_needed():
        revert = download.get("revert")
        if revert is not None:
            radio, previous = revert
            download["revert"] = None
            if previous != radio.value:
                radio.select(previous)

    def ask_download(files, revert=None):
        download["files"] = files
        download["revert"] = revert
        dialog_title.text = tr("需要下載")
        dialog_text.text = tr("需要下載約 {size}，要現在安裝嗎？", size=model_download.format_size(files))
        dialog_bar.set_visibility(False)
        dialog_ok.text = tr("安裝")
        dialog_ok.set_visibility(True)
        dialog.open()

    async def install():
        if job.lock.locked():
            ui.notify(tr("請等目前的處理完成後再安裝"), type="warning")
            return
        download["cancel"].clear()
        download["running"], download["done"] = True, (0, 0)
        dialog_title.text = tr("正在下載")
        dialog_ok.set_visibility(False)
        dialog_bar.set_visibility(True)
        failed = None
        async with job.lock:
            try:
                await run.io_bound(
                    model_download.download, download["files"],
                    lambda done, total: download.update(done=(done, total)), download["cancel"])
            except model_download.DownloadCancelled:
                pass
            except Exception:
                failed = _report_error("下載")
        download["running"] = False
        refresh_model_tags()
        if download["cancel"].is_set():
            revert_radio_if_needed()
            dialog.close()
        elif failed:
            download["files"] = model_download.still_missing(download["files"])
            dialog_title.text = tr("下載失敗")
            dialog_text.text = tr("請確認網路連線後重試。詳細原因記在 outputs 資料夾的 error_log.txt。")
            dialog_bar.set_visibility(False)
            dialog_ok.text = tr("重試")
            dialog_ok.set_visibility(True)
        else:
            download["revert"] = None
            dialog.close()
            ui.notify(tr("安裝完成"), type="positive")

    def cancel_download():
        if download["running"]:
            download["cancel"].set()
            dialog_text.text = tr("正在取消…")
        else:
            download["cancel"].set()
            revert_radio_if_needed()
            dialog.close()

    def show_download_progress():
        if download["running"] and not download["cancel"].is_set():
            done, total = download["done"]
            dialog_bar.value = done / total if total else 0
            dialog_text.text = f"{done / 1048576:.0f} / {total / 1048576:.0f} MB" if total else tr("正在連線…")

    async def on_model_pick(radio, previous):
        key = "sep_mode" if radio is sep_radio else "game_size"
        files = model_download.missing_files(**{key: radio.value})
        if files:
            ask_download(files, revert=(radio, previous))

    def ready_to_run(sep_mode):
        """缺模型時先詢問安裝，回傳 False。"""
        l_lang = lyric_lang_in.value if lyric_enabled_in.value else None
        files = model_download.missing_files(
            sep_mode=sep_mode, game_size=game_radio.value, shared=True, lyric_lang=l_lang,
        )
        if files:
            ask_download(files)
        return not files

    def on_lyric_toggle(_event=None):
        if lyric_enabled_in.value:
            files = model_download.missing_files(lyric_lang=lyric_lang_in.value)
            if files:
                ask_download(files)

    lyric_enabled_in.on_value_change(on_lyric_toggle)
    lyric_lang_in.on_value_change(on_lyric_toggle)

    # ---------------- 刪除快取確認 ----------------
    with ui.dialog() as delete_dialog, ui.card().classes("ec-card w-96 p-4 gap-3"):
        ui.label(tr("刪除快取")).classes("text-base font-bold")
        delete_dialog_text = ui.label().classes("text-sm break-all")
        with ui.row().classes("w-full justify-end gap-2"):
            ui.button(tr("取消"), color=None, on_click=delete_dialog.close) \
                .props("flat no-caps").classes("ec-btn-secondary ec-dialog-btn")
            delete_confirm_btn = ui.button(tr("確認刪除"), color=None) \
                .props("outline no-caps").classes("ec-btn-danger-outline ec-dialog-btn")

    dialog_ok.on_click(install)
    dialog_cancel.on_click(cancel_download)
    ui.timer(0.3, show_download_progress)
    refresh_model_tags()

    # ---------------- 事件 ----------------
    async def on_upload(event):
        folder = tempfile.mkdtemp(dir=UPLOAD_ROOT)
        path = os.path.join(folder, os.path.basename(event.file.name.replace("\\", "/")))
        await event.file.save(path)
        upload["path"] = path
        upload_label.text = tr("已選取：{name}", name=os.path.basename(path))
        clear_upload_btn.set_visibility(True)
        uploader.reset()

    def clear_upload():
        upload["path"] = None  # 檔案留到程式結束才刪，避免刪到正在處理中的來源
        upload_label.text = tr("尚未選擇本機音檔")
        clear_upload_btn.set_visibility(False)

    def refresh_cache_info():
        total = format_bytes(get_total_cache_usage())
        if song_select.value:
            song_sz = format_bytes(get_song_disk_usage(song_select.value))
            cache_size_label.text = tr("此曲 {song} · 快取總計 {total}", song=song_sz, total=total)
        else:
            cache_size_label.text = tr("快取總計 {total}", total=total)
        has_song = bool(song_select.value)
        open_cached_btn.set_enabled(has_song)
        delete_cached_btn.set_enabled(has_song)

    def refresh_songs(selected=None):
        choices = list_cached_songs()
        value = selected if selected in choices else (choices[0] if choices else None)
        song_select.set_options(choices, value=value)
        refresh_cache_info()

    song_select.on_value_change(lambda _: refresh_cache_info())
    refresh_cache_info()

    def ask_delete_cached():
        target = song_select.value
        if not target:
            return
        if (job.phase == "running" and target == job.current_label) or any(q["label"] == target for q in job.queue):
            ui.notify(tr("這首歌正在處理或排隊中，無法刪除"), type="warning")
            return
        size_str = format_bytes(get_song_disk_usage(target))
        delete_dialog_text.text = tr("確定要刪除「{song}」的所有輸出檔與分軌快取（{size}）嗎？", song=target, size=size_str)
        delete_dialog.open()

    def confirm_delete_cached():
        target = song_select.value
        delete_dialog.close()
        if not target:
            return
        if delete_cached_song(target):
            ui.notify(tr("已刪除：{song}", song=target), type="positive")
            refresh_songs()

    delete_confirm_btn.on_click(confirm_delete_cached)

    def current_settings():
        lang_val = lyric_lang_in.value
        mode_val = "auto" if lyric_mode_in.value == "auto" else ("pinyin" if lang_val == "zh" else "romaji")
        return MidiSettings(
            game_model_size=game_radio.value,
            auto_backing_voices=auto_backing_in.value,
            backing_voices=int(backing_in.value),
            manual_bpm=float(bpm_in.value or 0),
            quantize_strength=round(float(quant_in.value), 1),
            export_formats=[key for key, box in format_boxes.items() if box.value],
            quantize_mode=quant_mode_in.value,
            lyric_options=LyricOptions(
                enabled=bool(lyric_enabled_in.value),
                language=lang_val,
                output_mode=mode_val,
                reference_lyrics=str(lyric_ref_in.value or ""),
            ),
        )

    def submit_job(label, task_name, pipeline, *args):
        queued = enqueue_job(label, task_name, pipeline, *args)
        if queued:
            ui.notify(tr("已加入佇列：{label}", label=label), type="positive")
        return queued

    async def run_all():
        url = (url_input.value or "").strip()
        up_path = upload["path"]
        if not url and not up_path:
            ui.notify(tr("請輸入 YouTube 網址或上傳本地音訊檔案！"), type="warning")
            return
        if not ready_to_run(sep_radio.value):
            return
        label = os.path.basename(up_path) if up_path else url
        queued = submit_job(label, "處理", run_full_pipeline, url, up_path, sep_radio.value, reuse_in.value, current_settings())
        if queued:  # 排隊中就清空輸入欄，方便連續貼下一首
            url_input.value = ""
            clear_upload()

    async def rerun_midi(song_override=None, bpm_override=None):
        song_name = song_override or song_select.value
        if not song_name:
            ui.notify(tr("請先選擇一首已處理的歌曲"), type="warning")
            return
        if not ready_to_run(None):
            return
        settings = current_settings()
        if bpm_override is not None:
            bpm_in.value = bpm_override
            settings.manual_bpm = float(bpm_override)
        submit_job(song_name, "重做 MIDI", run_midi_only_pipeline, song_name, settings)

    async def download_zip():
        res = job.result
        if not res:
            return
        download_btn.set_enabled(False)
        download_btn.text = tr("正在打包…")
        try:
            zip_path = await run.io_bound(
                build_cover_pack_zip, SongPaths(res["song"]), res["song"], res.get("export_formats"),
            )
            ui.download.file(zip_path)
            refresh_cache_info()
        finally:
            download_btn.text = tr("下載素材包 (.zip)")
            download_btn.set_enabled(True)

    async def apply_alt_bpm():
        res = job.result
        if not res or not res.get("alt_tempo") or res["alt_tempo"][1] is None:
            return
        _, alt_val = res["alt_tempo"]
        await rerun_midi(song_override=res["song"], bpm_override=alt_val)

    uploader.on_upload(on_upload)
    clear_upload_btn.on_click(clear_upload)
    refresh_btn.on_click(lambda: refresh_songs(song_select.value))
    open_cached_btn.on_click(lambda: _open_folder(SongPaths(song_select.value).song_dir) if song_select.value else None)
    delete_cached_btn.on_click(ask_delete_cached)
    run_all_btn.on_click(run_all)
    rerun_btn.on_click(lambda: rerun_midi())
    cancel_btn.on_click(lambda: job.cancel_event.set())
    open_result_btn.on_click(lambda: _open_folder(job.result["song_dir"]) if job.result else None)
    download_btn.on_click(download_zip)
    dawproject_btn.on_click(lambda: ui.download.file(job.result["dawproject"]) if (job.result and job.result.get("dawproject")) else None)
    alt_bpm_btn.on_click(apply_alt_bpm)

    # ---------------- 畫面同步 ----------------
    shown = {"state": None, "queue_rev": -1}

    SYNC_PLAY_JS = (
        "(e) => {"
        "  const others = Array.from(document.querySelectorAll('audio')).filter(a => a !== e.target);"
        "  const active = others.find(a => !a.paused);"
        "  if (active && Number.isFinite(active.currentTime)) {"
        "    try { e.target.currentTime = Math.min(active.currentTime, e.target.duration || active.currentTime); } catch (_) {}"
        "  }"
        "  others.forEach(a => a.pause());"
        "}"
    )

    def show_result():
        result = job.result
        result_title.text = result["song"] + tr("（{value}）", value=result["badge"])
        kpis["BPM"].text = result["bpm"]
        kpis["KEY"].text = result["key"].split(" (")[0]
        kpis["PAD"].text = f"+{result['pad_sec']:.2f}s"
        kpis["和聲"].text = tr("{count} 聲部", count=result["voices"])
        kind, alt_val = result.get("alt_tempo") or (None, None)
        if kind == "half":
            alt_bpm_btn.text = tr("改用半速 {bpm} BPM 重做 MIDI", bpm=fmt_bpm(alt_val))
            alt_bpm_btn.set_visibility(True)
        elif kind == "double":
            alt_bpm_btn.text = tr("改用倍速 {bpm} BPM 重做 MIDI", bpm=fmt_bpm(alt_val))
            alt_bpm_btn.set_visibility(True)
        else:
            alt_bpm_btn.set_visibility(False)
        dawproject_btn.set_visibility(bool(result.get("dawproject")))
        summary_md.content = result["summary"]
        with players:
            for name, url in zip(STEM_NAMES, job.stem_urls):
                with ui.column().classes("ec-stem-row w-full gap-0"):
                    ui.label(tr(name)).classes("text-xs font-bold")
                    ui.audio(url).on("play", js_handler=SYNC_PLAY_JS)

    def render_queue():
        queue_list.clear()
        n_q = len(job.queue)
        queue_box.set_visibility(n_q > 0)
        if n_q == 0:
            return
        queue_header.text = tr("待處理佇列（{count}）", count=n_q)
        with queue_list:
            for idx, item in enumerate(job.queue, start=1):
                with ui.row().classes("w-full items-center justify-between no-wrap gap-1"):
                    ui.label(f"{idx}. {item['label']}").classes("text-xs truncate opacity-80")
                    ui.button(icon="close", color=None, on_click=lambda q=item["id"]: remove_queued_job(q)) \
                        .props("flat dense round size=xs")

    main_buttons = ((run_all_btn, "開始處理", "play_arrow"), (rerun_btn, "只重做 MIDI", "auto_fix_high"))

    def show_button(button, label, icon):
        if job.phase == "running" and label != "加入佇列":
            return  # 完成提示的計時器晚到時，不蓋掉新一輪的狀態
        if button.text == tr(label):
            return
        button.text = tr(label)
        button.props(f"icon={icon}")
        # 兩個名稱輪流用，CSS 動畫才會重新播放
        flip = "ec-fade-a" not in button.classes
        button.classes(add="ec-fade-a" if flip else "ec-fade-b", remove="ec-fade-b" if flip else "ec-fade-a")

    def sync():
        running = job.phase == "running"
        if running:
            cancelling = job.cancel_event.is_set()
            message_label.text = job.desc
            minutes, seconds = divmod(int(time.monotonic() - job.started), 60)
            elapsed_label.text = tr("已經過 {time}", time=f"{minutes}:{seconds:02d}")
            pct_label.text = f"{int(job.progress * 100)}%"
            progress_bar.value = job.progress
            current = next(i for i, (_, limit) in enumerate(STEPS) if job.progress < limit)
            for i, chip in enumerate(chips):
                state = "is-done" if i < current else ("is-active" if i == current else "")
                chip.classes(add=state, remove=" ".join({"is-done", "is-active"} - {state}))
            cancel_notice.set_visibility(cancelling)
            cancel_btn.set_enabled(not cancelling)

        if job.queue_rev != shown["queue_rev"]:
            shown["queue_rev"] = job.queue_rev
            render_queue()

        state = (job.run_id, job.phase)
        if state == shown["state"]:
            return
        first_render = shown["state"] is None
        shown["state"] = state
        status_pill.text = {"idle": "READY", "running": "RUNNING", "done": "COMPLETE",
                            "cancelled": "CANCELLED", "error": "ERROR"}[job.phase]
        idle_box.set_visibility(job.phase == "idle")
        progress_box.set_visibility(running)
        cancelled_box.set_visibility(job.phase == "cancelled")
        error_box.set_visibility(job.phase == "error")
        result_box.set_visibility(job.phase == "done")
        finished = job.phase == "done" and not first_render
        for button, label, icon in main_buttons:
            button.set_enabled(True)
            if running:
                show_button(button, "加入佇列", "playlist_add")
            elif finished:
                show_button(button, "處理完成", "check")
                ui.timer(1.6, lambda b=button, t=label, i=icon: show_button(b, t, i), once=True)
            else:
                show_button(button, label, icon)
        players.clear()  # 重新處理時停止試聽
        cancelled_label.text = job.message
        error_md.content = job.message if job.phase == "error" else ""
        if job.phase == "done":
            show_result()
            if not first_render:
                refresh_songs(job.result["song"])

    sync()
    ui.timer(0.25, sync)


# ---------------------------------------------------------------------------
# 啟動
# ---------------------------------------------------------------------------
def _on_shutdown():
    """關閉視窗：清掉暫存；若流程還在跑，直接結束程序，不等運算完成。"""
    job.cancel_event.set()
    shutil.rmtree(UPLOAD_ROOT, ignore_errors=True)
    if job.lock.locked():
        shutil.rmtree(job.temp_dir, ignore_errors=True)
        os._exit(0)


def run_app(native=True):
    """native=True 開獨立桌面視窗；False 則開瀏覽器（除錯用）。"""
    app.on_shutdown(_on_shutdown)
    options = {}
    if native:
        app.native.window_args["min_size"] = (960, 640)
        app.native.settings["ALLOW_DOWNLOADS"] = True
        options["window_size"] = (1280, 860)
    ui.run(
        host="127.0.0.1",
        port=find_open_port(7860, 7959),
        title="Vopre",
        favicon=FAVICON_PATH if os.path.isfile(FAVICON_PATH) else None,
        language={"zhtw": "zh-TW", "en": "en-US", "ja": "ja"}[language()],
        native=native,
        show=not native,
        reload=False,
        show_welcome_message=False,
        **options,
    )


if __name__ == "__main__":
    run_app(native=False)

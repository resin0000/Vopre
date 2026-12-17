"""
EasyCover 主程式：NiceGUI 介面與處理流程協調。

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
import webbrowser
import tempfile
import threading
import time
import traceback

from nicegui import app, run, ui
from nicegui.native import find_open_port

from audio_sep import (
    analyze_harmonic_chroma,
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
    write_padded_wav,
)
from config import (
    APP_HOME,
    DEFAULT_EXPORT_FORMATS,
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
from update_check import DOWNLOAD_PAGE, REPO, check_for_update
from version import __version__
import model_download
from midi_transcribe import transcribe_backing_vocal, transcribe_main_vocal
from music_key import estimate_key
from pack_export import fmt_bpm, resolve_midi_tempo, write_info_and_pack_zip
from progress_messages import PlayfulProgress, play_done_chime, report_stage
from song_cache import (
    SongPaths,
    list_cached_songs,
    load_meta,
    migrate_legacy_layout,
    resolve_song_paths,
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
    for stale in (paths.dry_main, paths.dry_backing):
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
    """主唱與和聲去混響（只給轉 MIDI 用），結果存進快取。"""
    dry_main, dry_backing = dereverb_stems_for_midi([paths.raw_main, paths.raw_backing], temp_dir)
    os.makedirs(paths.cache_dir, exist_ok=True)
    shutil.copy2(dry_main, paths.dry_main)
    shutil.copy2(dry_backing, paths.dry_backing)


def _produce_outputs(paths, settings, use_gpu, temp_dir, progress, mode_badge, cancel_event):
    """從快取裡的原始分軌產出所有成品，回傳結果 dict（介面摘要、zip 路徑與重點數值）。"""
    meta = load_meta(paths)

    # 1. 只跟原始分軌有關的分析：算過就記在 meta.json，下次重做 MIDI 直接沿用
    with ThreadPoolExecutor(max_workers=1) as pool:
        chroma_job = None
        if meta.get("inst_chroma") is None:
            chroma_job = pool.submit(analyze_harmonic_chroma, paths.raw_inst)  # 純 CPU，和去混響同時跑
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
            meta["inst_chroma"] = chroma_job.result()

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
    dry_backing = os.path.join(temp_dir, "dry_backing_padded.wav")
    write_padded_wav(paths.dry_main, dry_main, pad_sec)
    write_padded_wav(paths.dry_backing, dry_backing, pad_sec)
    _checkpoint(cancel_event, "分軌對齊")

    # 3. 主唱 MIDI（先用伴奏估調性，讓轉譜在兩個半音間猶豫時優先選調內音）
    report_stage(progress, 0.76, "main_midi")
    prelim_key = estimate_key(meta["inst_chroma"])
    overlap_warnings = transcribe_main_vocal(
        dry_main,
        paths.main_mid,
        midi_tempo=bpm,
        backing_audio_path=dry_backing,
        use_gpu=use_gpu,
        scale_pitch_classes=prelim_key.scale_pitch_classes,
        quantize_strength=settings.quantize_strength,
        game_model_size=settings.game_model_size,
    )
    key_info = estimate_key(meta["inst_chroma"], paths.main_mid)  # 再結合主唱音符確認一次
    meta["key"] = key_info.label
    save_meta(paths, meta)
    _checkpoint(cancel_event, "主唱轉譜")

    # 4. 和聲 MIDI
    report_stage(progress, 0.86, "backing_midi")
    used_voices = transcribe_backing_vocal(
        dry_backing,
        paths.backing_mid,
        midi_tempo=bpm,
        backing_voices=settings.backing_voices,
        auto_voices=settings.auto_backing_voices,
        main_audio_path=dry_main,
        main_mid_path=paths.main_mid,
        scale_pitch_classes=key_info.scale_pitch_classes,
    )
    _checkpoint(cancel_event, "和聲轉譜")

    # 5. 匯出與打包
    report_stage(progress, 0.95, "pack_zip")
    summary_md, zip_path = write_info_and_pack_zip(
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
    )
    if cancel_event.is_set():  # 打包途中按了取消：不交付素材包
        os.remove(zip_path)
        raise PipelineCancelled("DAW 打包")
    return {
        "song": paths.song_name,
        "badge": mode_badge,
        "summary": summary_md,
        "zip": zip_path,
        "bpm": fmt_bpm(bpm),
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
# 處理任務狀態（全應用唯一；介面用計時器讀取，重新整理頁面也不會遺失）
# ---------------------------------------------------------------------------
class Job:
    def __init__(self):
        self.lock = asyncio.Lock()  # 單一排隊名額：兩條流程共用，避免搶 GPU
        self.cancel_event = threading.Event()
        self.run_id = 0
        self.phase = "idle"  # idle | running | done | cancelled | error
        self.progress = 0.0
        self.started = 0.0
        self.desc = ""
        self.result = None
        self.message = ""  # 取消說明或錯誤摘要
        self.stem_urls = []
        self.temp_dir = None

    def update(self, value, desc):
        self.progress = value
        self.desc = desc or ""


job = Job()


async def start_job(task_name, pipeline, *args):
    """執行一條流程。已有流程在跑時回傳 False。"""
    if job.lock.locked():
        return False
    async with job.lock:
        job.cancel_event.clear()
        job.run_id += 1
        job.started = time.monotonic()
        job.phase, job.progress, job.desc = "running", 0.0, tr("正在準備...")
        job.result, job.message, job.stem_urls = None, "", []
        job.temp_dir = tempfile.mkdtemp()

        def work():
            with PlayfulProgress(job.update) as progress:
                return pipeline(*args, job.temp_dir, progress, job.cancel_event)

        try:
            result = await run.io_bound(work)
            if result is None:  # 程式正在關閉
                return True
            job.stem_urls = [
                app.add_media_file(local_file=path, url_path=f"/stems/{os.getpid()}-{job.run_id}/{i}.wav")
                for i, path in enumerate(result["stems"])
            ]
            job.result, job.progress, job.phase = result, 1.0, "done"
            play_done_chime()
        except PipelineCancelled as exc:
            job.message = tr("已於「{step}」步驟完成後停止；未產生素材包，已完成的分軌快取會保留。", step=tr(str(exc)))
            job.phase = "cancelled"
        except Exception:
            job.message = _report_error(task_name)
            job.phase = "error"
        finally:
            shutil.rmtree(job.temp_dir, ignore_errors=True)
    return True


# ---------------------------------------------------------------------------
# 介面
# ---------------------------------------------------------------------------
CODE_DIR = os.path.dirname(os.path.abspath(__file__))
ROOT_DIR = os.path.dirname(CODE_DIR)
FAVICON_PATH = os.path.join(ROOT_DIR, "assets", "favicon.ico")
UI_SETTINGS_PATH = os.path.join(APP_HOME, "ui_settings.json")
UPLOAD_ROOT = tempfile.mkdtemp(prefix="easycover_upload_")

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
                ui.label(f"EasyCover v{__version__}").classes("text-base font-bold")
                ui.label(tr("作者：resin0000")).classes("text-sm")
                ui.label(tr("開源軟體，採用 GPL-3.0 授權。")).classes("text-sm")
                ui.label(tr("AI 模型與第三方元件依各自作者的條款。")).classes("text-sm opacity-70")
                for label, url in ((tr("原始碼"), REPO_URL), (tr("模型與第三方元件"), f"{REPO_URL}/blob/main/THIRD_PARTY_NOTICES.md")):
                    ui.button(label, icon="open_in_new", color=None, on_click=lambda u=url: webbrowser.open(u)).props("flat no-caps").classes("ec-btn-secondary w-full")
                with ui.row().classes("w-full justify-end"):
                    ui.button(tr("關閉"), color=None, on_click=about.close).props("unelevated no-caps").classes("ec-btn-primary ec-dialog-btn")
            version_btn = ui.button(f"v{__version__}", icon="info", color=None, on_click=about.open).props("flat dense no-caps").classes("text-xs font-bold opacity-70")
            version_btn.tooltip(tr("關於 EasyCover"))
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
                        refresh_btn = ui.button(tr("重新整理"), icon="refresh", color=None) \
                            .props("flat no-caps").classes("ec-btn-secondary")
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
                sep_radio = CardRadio([("fast", tr("快速")), ("quality", tr("高品質"))], pick_default_sep_mode(MODEL_DIR), columns=2,
                                      on_select=lambda radio, previous: on_model_pick(radio, previous))
                sep_hint = ui.label().classes("ec-hint ec-sep-hint")
                sep_hints = {"fast": tr("速度快。只要伴奏的話很夠用。"), "quality": tr("和聲分得比較乾淨，時間約 2 倍多。")}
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

                with ui.column().classes("ec-subcard w-full px-3 py-2 gap-0"):
                    with ui.row().classes("w-full items-center justify-between"):
                        _field_label(tr("節奏對齊（建議 0.3）"))
                        quant_label = ui.label().classes("ec-mono ec-accent-text text-xs font-bold")
                    quant_in = ui.slider(min=0.0, max=0.8, step=0.1, value=0.0).props("snap")
                    quant_label.bind_text_from(quant_in, "value", backward=lambda v: f"{v:.1f}" if v else tr("0 · 關閉"))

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
                    summary_md = ui.markdown().classes("ec-summary w-full")
                    _section(tr("三軌試聽 · 單軌切換"))
                    players = ui.column().classes("w-full gap-1")
                    download_btn = ui.button(tr("下載素材包 (.zip)"), icon="download", color=None) \
                        .props("unelevated no-caps").classes("ec-btn-primary w-full")

    # ---------------- 模型下載 ----------------
    with ui.dialog().props("persistent") as dialog, ui.card().classes("ec-card w-96 p-4 gap-3"):
        dialog_title = ui.label().classes("text-base font-bold")
        dialog_text = ui.label().classes("text-sm")
        dialog_bar = ui.linear_progress(value=0, show_value=False).props("rounded size=10px")
        with ui.row().classes("w-full justify-end gap-2"):
            dialog_cancel = ui.button(tr("取消"), color=None).props("flat no-caps").classes("ec-btn-secondary ec-dialog-btn")
            dialog_ok = ui.button(tr("安裝"), color=None).props("unelevated no-caps").classes("ec-btn-primary ec-dialog-btn")
    download = {"files": [], "running": False, "cancel": threading.Event(), "done": (0, 0)}

    def refresh_model_tags():
        sep_radio.mark_missing(lambda key: bool(model_download.missing_files(sep_mode=key)))
        game_radio.mark_missing(lambda key: bool(model_download.missing_files(game_size=key)))

    def ask_download(files):
        download["files"] = files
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
            dialog.close()
        elif failed:
            download["files"] = model_download.still_missing(download["files"])
            dialog_title.text = tr("下載失敗")
            dialog_text.text = tr("請確認網路連線後重試。詳細原因記在 outputs 資料夾的 error_log.txt。")
            dialog_bar.set_visibility(False)
            dialog_ok.text = tr("重試")
            dialog_ok.set_visibility(True)
        else:
            dialog.close()
            ui.notify(tr("安裝完成"), type="positive")

    def cancel_download():
        if download["running"]:
            download["cancel"].set()
            dialog_text.text = tr("正在取消…")
        else:
            download["cancel"].set()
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
            ask_download(files)

    def ready_to_run(sep_mode):
        """缺模型時先詢問安裝，回傳 False。"""
        files = model_download.missing_files(sep_mode=sep_mode, game_size=game_radio.value, shared=True)
        if files:
            ask_download(files)
        return not files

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

    def refresh_songs(selected=None):
        choices = list_cached_songs()
        value = selected if selected in choices else (choices[0] if choices else None)
        song_select.set_options(choices, value=value)

    def current_settings():
        return MidiSettings(
            game_model_size=game_radio.value,
            auto_backing_voices=auto_backing_in.value,
            backing_voices=int(backing_in.value),
            manual_bpm=float(bpm_in.value or 0),
            quantize_strength=round(float(quant_in.value), 1),
            export_formats=[key for key, box in format_boxes.items() if box.value],
        )

    async def launch(task_name, pipeline, *args):
        if not await start_job(task_name, pipeline, *args):
            ui.notify(tr("目前已有處理流程執行中"), type="warning")

    async def run_all():
        url = (url_input.value or "").strip()
        if not ready_to_run(sep_radio.value):
            return
        await launch("處理", run_full_pipeline, url, upload["path"], sep_radio.value, reuse_in.value, current_settings())

    async def rerun_midi():
        if not song_select.value:
            ui.notify(tr("請先選擇一首已處理的歌曲"), type="warning")
            return
        if not ready_to_run(None):
            return
        await launch("重做 MIDI", run_midi_only_pipeline, song_select.value, current_settings())

    uploader.on_upload(on_upload)
    clear_upload_btn.on_click(clear_upload)
    refresh_btn.on_click(lambda: refresh_songs(song_select.value))
    run_all_btn.on_click(run_all)
    rerun_btn.on_click(rerun_midi)
    cancel_btn.on_click(lambda: job.cancel_event.set())
    download_btn.on_click(lambda: ui.download.file(job.result["zip"]) if job.result else None)

    # ---------------- 畫面同步 ----------------
    shown = {"state": None}

    def show_result():
        result = job.result
        result_title.text = result["song"] + tr("（{value}）", value=result["badge"])
        kpis["BPM"].text = result["bpm"]
        kpis["KEY"].text = result["key"].split(" (")[0]
        kpis["PAD"].text = f"+{result['pad_sec']:.2f}s"
        kpis["和聲"].text = tr("{count} 聲部", count=result["voices"])
        summary_md.content = result["summary"]
        with players:
            for name, url in zip(STEM_NAMES, job.stem_urls):
                with ui.column().classes("ec-stem-row w-full gap-0"):
                    ui.label(tr(name)).classes("text-xs font-bold")
                    # 開始播放某一軌時暫停其他軌
                    ui.audio(url).on("play", js_handler="(e) => document.querySelectorAll('audio')"
                                                        ".forEach(a => a !== e.target && a.pause())")

    main_buttons = ((run_all_btn, "開始處理", "play_arrow"), (rerun_btn, "只重做 MIDI", "auto_fix_high"))

    def show_button(button, label, icon):
        if job.phase == "running" and label != "處理中…":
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
            button.set_enabled(not running)
            if running:
                show_button(button, "處理中…", "hourglass_top")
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
        title="EasyCover",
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

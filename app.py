"""
EasyCover 主程式：Gradio 介面與處理流程協調。

兩個入口共用同一段「產出」流程（_produce_outputs）：
- 新歌曲：讀取來源 → 三軌分離 → 產出
- 已處理的歌曲：直接用快取裡的原始分軌 → 產出

產出流程：去混響 → 拍點／調性分析 → 決定 BPM 與前置空白 → 輸出補好空白的分軌
          → 主唱 MIDI → 和聲 MIDI → 各格式匯出與打包
"""
import runtime_env  # noqa: F401  # 必須最先載入：設定 CPU 執行緒上限

from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from datetime import datetime
import os
import shutil
import tempfile
import traceback

import gradio as gr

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
    DEFAULT_EXPORT_FORMATS,
    DEVICE_STATUS_TEXT,
    ERROR_LOG_PATH,
    EXPORT_FORMAT_CHOICES,
    MODEL_DIR,
    SEP_MODE_CHOICES,
    compute_device_context,
    get_sep_mode_info,
    gpu_throttle,
    pick_default_sep_mode,
    resolve_compute_device,
)
from game_engine import GAME_MODEL_CHOICES, pick_default_game_size
from midi_transcribe import transcribe_backing_vocal, transcribe_main_vocal
from music_key import estimate_key
from pack_export import resolve_midi_tempo, write_info_and_pack_zip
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
    """介面上「MIDI 與匯出設定」「硬體設定」的值。"""
    game_model_size: str
    auto_backing_voices: bool
    backing_voices: int
    manual_bpm: float
    quantize_strength: float
    gpu_limit_pct: int
    export_formats: list
    compute_device: str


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
    return f"### {task_name}發生錯誤\n`{last_line}`\n\n完整錯誤紀錄：`{ERROR_LOG_PATH}`"


# ---------------------------------------------------------------------------
# 處理步驟
# ---------------------------------------------------------------------------
def _separate_new_stems(paths, source_id, url, uploaded_audio, use_gpu, device_label, temp_dir, progress, sep_mode):
    """下載／轉檔並重新分離三軌；舊的去混響與分析結果一併作廢。"""
    mode_info = get_sep_mode_info(sep_mode)
    meta = {"source_id": source_id, "sep_quality": None}  # 分離到一半失敗時，下次會重新分離
    save_meta(paths, meta)
    for stale in (paths.dry_main, paths.dry_backing):
        if os.path.exists(stale):
            os.remove(stale)

    report_stage(progress, 0.05, "prepare_audio")
    source_wav = prepare_source_wav(url, uploaded_audio, temp_dir)
    separate_three_stems(
        source_wav, temp_dir, paths,
        use_gpu=use_gpu, device_label=device_label, progress=progress, sep_mode=sep_mode,
    )

    meta["sep_quality"] = mode_info["quality_name"]
    save_meta(paths, meta)


def _make_dry_stems(paths, temp_dir):
    """主唱與和聲去混響（只給轉 MIDI 用），結果存進快取。"""
    dry_main, dry_backing = dereverb_stems_for_midi([paths.raw_main, paths.raw_backing], temp_dir)
    os.makedirs(paths.cache_dir, exist_ok=True)
    shutil.copy2(dry_main, paths.dry_main)
    shutil.copy2(dry_backing, paths.dry_backing)


def _produce_outputs(paths, settings, use_gpu, temp_dir, progress, mode_badge):
    """從快取裡的原始分軌產出所有成品，回傳 (介面摘要, zip 路徑)。"""
    meta = load_meta(paths)

    # 1. 只跟原始分軌有關的分析：算過就記在 meta.json，下次重做 MIDI 直接沿用
    with ThreadPoolExecutor(max_workers=1) as pool:
        chroma_job = None
        if meta.get("inst_chroma") is None:
            chroma_job = pool.submit(analyze_harmonic_chroma, paths.raw_inst)  # 純 CPU，和去混響同時跑
        if not paths.has_dry_stems():
            report_stage(progress, 0.60, "dereverb")
            _make_dry_stems(paths, temp_dir)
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

    report_stage(progress, 0.72, "pad_stems")
    for raw, out in ((paths.raw_inst, paths.out_inst), (paths.raw_main, paths.out_main), (paths.raw_backing, paths.out_backing)):
        write_padded_wav(raw, out, pad_sec)
    dry_main = os.path.join(temp_dir, "dry_main_padded.wav")
    dry_backing = os.path.join(temp_dir, "dry_backing_padded.wav")
    write_padded_wav(paths.dry_main, dry_main, pad_sec)
    write_padded_wav(paths.dry_backing, dry_backing, pad_sec)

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

    # 5. 匯出與打包
    report_stage(progress, 0.95, "pack_zip")
    return write_info_and_pack_zip(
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


# ---------------------------------------------------------------------------
# 介面入口
# ---------------------------------------------------------------------------
def run_full_pipeline(
    url, uploaded_audio, sep_mode, reuse_stem_cache,
    game_model_size, auto_backing_voices, backing_voices, manual_bpm, quantize_strength,
    gpu_limit_pct, export_formats, compute_device,
    progress=gr.Progress(),
):
    settings = MidiSettings(game_model_size, auto_backing_voices, backing_voices, manual_bpm, quantize_strength,
                            gpu_limit_pct, export_formats, compute_device)
    temp_dir = tempfile.mkdtemp()
    try:
        use_gpu, device_label = resolve_compute_device(compute_device)
        mode_info = get_sep_mode_info(sep_mode)
        with PlayfulProgress(progress) as prog:
            with compute_device_context(use_gpu), gpu_throttle(gpu_limit_pct if use_gpu else 100):
                report_stage(prog, 0.02, "probe_source")
                title, source_id = probe_source(url, uploaded_audio)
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
                        paths, source_id, url, uploaded_audio, use_gpu, device_label, temp_dir, prog, sep_mode=sep_mode,
                    )

                summary_md, zip_path = _produce_outputs(
                    paths, settings, use_gpu, temp_dir, prog,
                    mode_badge="沿用分離快取" if stems_ready else "製備完成",
                )
            prog(1.0, desc="全部處理完成！")
        play_done_chime()
        return (
            summary_md,
            gr.update(value=zip_path, interactive=True),
            gr.update(choices=list_cached_songs(), value=paths.song_name),
        )
    except Exception:
        return _report_error("處理"), gr.update(value=None, interactive=False), gr.update()
    finally:
        shutil.rmtree(temp_dir, ignore_errors=True)


def run_midi_only_pipeline(
    song_name,
    game_model_size, auto_backing_voices, backing_voices, manual_bpm, quantize_strength,
    gpu_limit_pct, export_formats, compute_device,
    progress=gr.Progress(),
):
    if not song_name:
        return "### 請先從下拉選單選擇一首已處理的歌曲", gr.update(value=None, interactive=False)

    settings = MidiSettings(game_model_size, auto_backing_voices, backing_voices, manual_bpm, quantize_strength,
                            gpu_limit_pct, export_formats, compute_device)
    temp_dir = tempfile.mkdtemp()
    try:
        paths = SongPaths(song_name)
        migrate_legacy_layout(paths)
        if not paths.has_raw_stems():
            return "### 找不到該曲目的分軌音檔，請重新執行完整流程", gr.update(value=None, interactive=False)

        use_gpu, _ = resolve_compute_device(compute_device)
        with PlayfulProgress(progress) as prog:
            with compute_device_context(use_gpu), gpu_throttle(gpu_limit_pct if use_gpu else 100):
                summary_md, zip_path = _produce_outputs(paths, settings, use_gpu, temp_dir, prog, mode_badge="只重做 MIDI")
            prog(1.0, desc="MIDI 重做完成！")
        play_done_chime()
        return summary_md, gr.update(value=zip_path, interactive=True)
    except Exception:
        return _report_error("重做 MIDI "), gr.update(value=None, interactive=False)
    finally:
        shutil.rmtree(temp_dir, ignore_errors=True)


def refresh_cached_song_choices():
    choices = list_cached_songs()
    return gr.update(choices=choices, value=choices[0] if choices else None)


# ---------------------------------------------------------------------------
# 介面
# ---------------------------------------------------------------------------
ASSETS_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "assets")
FAVICON_PATH = os.path.join(ASSETS_DIR, "favicon.ico")


def _build_header_html(device_status: str) -> str:
    """建立含 EasyCover 品牌圖示、三軌儀表與硬體狀態的頂部視覺橫條。"""
    return f"""
    <div style="width:100%;background:#F4F3EE;color:#141413;border-radius:14px;overflow:hidden;
                border:1px solid #D6D4CC;display:grid;grid-template-columns:1.1fr 0.9fr;margin-bottom:6px;">
      <div style="padding:18px 26px;border-right:1.5px solid #141413;display:flex;flex-direction:column;justify-content:space-between;gap:12px;">
        <div style="display:flex;align-items:center;gap:14px;">
          <svg viewBox="0 0 256 256" width="52" height="52" style="flex-shrink:0;">
            <path fill-rule="evenodd" fill="#0B0B0C" d="M 44 0 H 212 A 44 44 0 0 1 256 44 V 54 C 122 26, 48 68, 48 128 C 48 188, 122 230, 256 202 V 212 A 44 44 0 0 1 212 256 H 44 A 44 44 0 0 1 0 212 V 44 A 44 44 0 0 1 44 0 Z"/>
            <rect x="118" y="115" width="114" height="26" rx="13" fill="#0B0B0C"/>
          </svg>
          <div>
            <div style="font-size:32px;font-weight:900;letter-spacing:-0.04em;line-height:1;color:#141413;">EasyCover</div>
            <div style="font-size:13px;color:#5C5B57;margin-top:4px;">簡易取得 Vocal 分軌與 MIDI（產出僅供參考）</div>
          </div>
        </div>
        <div style="display:inline-flex;align-items:center;gap:8px;font-size:12px;color:#141413;
                    font-family:Consolas,monospace;border-top:1px solid #D6D4CC;padding-top:10px;">
          <span style="width:8px;height:8px;border-radius:50%;background:#FF4D00;display:inline-block;"></span>
          <span>硬體狀態：{device_status}</span>
        </div>
      </div>
      <div style="display:grid;grid-template-rows:1fr 1fr 1fr;">
        <div style="padding:0 22px;border-bottom:1px solid #141413;display:flex;align-items:center;justify-content:space-between;font-size:13px;font-weight:700;color:#141413;">
          <div><span style="font-family:Consolas,monospace;font-size:11px;color:#FF4D00;margin-right:10px;">01</span>伴奏軌 Instrumental</div>
          <svg viewBox="0 0 180 28" width="180" height="28"><path d="M0 14 L8 6 L16 22 L24 4 L32 24 L40 8 L48 20 L56 6 L64 22 L72 8 L80 20 L88 6 L96 22 L104 8 L112 20 L120 6 L128 22 L136 8 L144 20 L152 8 L160 20 L168 10 L176 18" fill="none" stroke="#141413" stroke-width="2"/></svg>
        </div>
        <div style="padding:0 22px;border-bottom:1px solid #141413;background:#141413;color:#F4F3EE;display:flex;align-items:center;justify-content:space-between;font-size:13px;font-weight:700;">
          <div><span style="font-family:Consolas,monospace;font-size:11px;color:#FF4D00;margin-right:10px;">02</span>主唱 + MIDI</div>
          <svg viewBox="0 0 180 28" width="180" height="28"><rect x="0" y="9" width="32" height="8" rx="1.5" fill="#FF4D00"/><rect x="38" y="15" width="24" height="8" rx="1.5" fill="#F4F3EE"/><rect x="68" y="5" width="40" height="8" rx="1.5" fill="#FF4D00"/><rect x="114" y="12" width="28" height="8" rx="1.5" fill="#F4F3EE"/><rect x="148" y="7" width="32" height="8" rx="1.5" fill="#FF4D00"/></svg>
        </div>
        <div style="padding:0 22px;display:flex;align-items:center;justify-content:space-between;font-size:13px;font-weight:700;color:#141413;">
          <div><span style="font-family:Consolas,monospace;font-size:11px;color:#FF4D00;margin-right:10px;">03</span>和聲聲部 Harmony</div>
          <svg viewBox="0 0 180 28" width="180" height="28"><rect x="0" y="5" width="38" height="6" rx="1" fill="#141413"/><rect x="0" y="16" width="38" height="6" rx="1" fill="#9C9A92"/><rect x="46" y="8" width="48" height="6" rx="1" fill="#141413"/><rect x="46" y="18" width="48" height="6" rx="1" fill="#9C9A92"/><rect x="104" y="5" width="70" height="6" rx="1" fill="#FF4D00"/><rect x="104" y="16" width="70" height="6" rx="1" fill="#9C9A92"/></svg>
        </div>
      </div>
    </div>
    """


with gr.Blocks(title="EasyCover") as app:
    gr.HTML(_build_header_html(DEVICE_STATUS_TEXT))

    with gr.Row():
        with gr.Column(scale=6):
            with gr.Tabs():
                with gr.Tab("新歌曲"):
                    url_input = gr.Textbox(label="YouTube 連結", placeholder="https://www.youtube.com/watch?v=...")
                    audio_input = gr.Audio(type="filepath", label="或上傳音檔（WAV / FLAC / MP3）")
                    sep_mode_in = gr.Radio(
                        choices=SEP_MODE_CHOICES,
                        value=pick_default_sep_mode(MODEL_DIR),
                        label="分軌模型方案（效能版體積小速度快／品質版分離最乾淨）",
                    )
                    reuse_cache_in = gr.Checkbox(value=True, label="同一首歌沿用上次的分離結果")
                    run_all_btn = gr.Button("開始處理", variant="primary")

                with gr.Tab("已處理的歌曲"):
                    with gr.Row():
                        initial_songs = list_cached_songs()
                        cached_song_dd = gr.Dropdown(
                            choices=initial_songs,
                            value=initial_songs[0] if initial_songs else None,
                            label="選擇曲目",
                            scale=4,
                        )
                        refresh_cache_btn = gr.Button("重新整理", scale=1)
                    rerun_midi_btn = gr.Button("只重做 MIDI", variant="primary")

            gr.Markdown("### MIDI 與匯出設定")
            game_model_in = gr.Radio(
                choices=GAME_MODEL_CHOICES,
                value=pick_default_game_size(MODEL_DIR),
                label="主唱轉譜模型體量（本機尚未下載時會自動下載）",
            )
            with gr.Row():
                auto_backing_in = gr.Checkbox(value=True, label="自動偵測和聲聲部數")
                backing_voices_in = gr.Slider(
                    minimum=0, maximum=4, step=1, value=1, label="手動指定和聲聲部（取消自動時生效，0 = 關閉）"
                )
            with gr.Row():
                manual_bpm_in = gr.Number(value=0, precision=2, label="手動指定 BPM（0 = 自動偵測，可輸入小數）")
                quantize_in = gr.Slider(
                    minimum=0.0, maximum=0.8, step=0.1, value=0.0,
                    label="主唱節奏對齊強度（往 1/16 拍靠攏；0 = 關閉，建議 0.3）",
                )
            export_formats_in = gr.CheckboxGroup(
                choices=EXPORT_FORMAT_CHOICES,
                value=DEFAULT_EXPORT_FORMATS,
                label="專案匯出格式（可多選）",
            )

            gr.Markdown("### 硬體設定")
            compute_device_in = gr.Radio(
                choices=[("自動（有顯卡用 GPU）", "auto"), ("僅用 GPU", "gpu"), ("僅用 CPU", "cpu")],
                value="auto",
                label="運算裝置",
            )
            gpu_limit_in = gr.Slider(minimum=30, maximum=100, step=5, value=85, label="顯示卡使用上限（%）")

        with gr.Column(scale=4):
            result_md = gr.Markdown("### 尚未處理歌曲\n請在左側輸入連結或上傳音檔後點擊「開始處理」。")
            pack_download = gr.DownloadButton("下載素材包 (.zip)", interactive=False)

    midi_settings = [
        game_model_in, auto_backing_in, backing_voices_in, manual_bpm_in, quantize_in,
        gpu_limit_in, export_formats_in, compute_device_in,
    ]
    # 兩個按鈕共用同一個排隊名額：同一時間只會跑一條流程，避免搶 GPU 與互相干擾裝置設定
    run_all_btn.click(
        fn=run_full_pipeline,
        inputs=[url_input, audio_input, sep_mode_in, reuse_cache_in, *midi_settings],
        outputs=[result_md, pack_download, cached_song_dd],
        concurrency_id="pipeline",
        concurrency_limit=1,
    )
    rerun_midi_btn.click(
        fn=run_midi_only_pipeline,
        inputs=[cached_song_dd, *midi_settings],
        outputs=[result_md, pack_download],
        concurrency_id="pipeline",
        concurrency_limit=1,
    )
    refresh_cache_btn.click(fn=refresh_cached_song_choices, inputs=[], outputs=[cached_song_dd])


if __name__ == "__main__":
    app.launch(inbrowser=True, favicon_path=FAVICON_PATH if os.path.isfile(FAVICON_PATH) else None)

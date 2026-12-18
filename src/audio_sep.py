"""
音訊來源、三軌分離與去混響：
- 來源識別（YouTube 影片 ID / 上傳檔案內容雜湊），供快取與流水編號使用
- 下載或轉檔成 44.1 kHz 立體聲 WAV
- 第一階段 BS-RoFormer 拆「全人聲 / 伴奏」，第二階段 Mel-RoFormer Karaoke 拆「主唱 / 和聲」
- 轉 MIDI 用的去混響副本
- 伴奏的諧波色度（給調性判斷用）
"""
from contextlib import contextmanager
from i18n import tr
import hashlib
import os
import re
import shutil

import librosa
import numpy as np
import soundfile as sf
import yt_dlp
from audio_separator.separator import Separator

from config import (
    APP_HOME,
    DEFAULT_SEP_MODE,
    DEVICE_PROFILE,
    HAS_TORCH,
    MODEL_DIR,
    clear_memory,
    get_sep_mode_info,
    resolve_dereverb_model,
)
from device_utils import resolve_onnx_providers
from progress_messages import report_stage
from song_cache import save_cached_audio

if HAS_TORCH:
    import torch


def sanitize_filename(name):
    cleaned = re.sub(r'[\\/*?:"<>|]', "_", name).strip()
    return cleaned if cleaned else "Untitled_Song"


# ---------------------------------------------------------------------------
# 來源
# ---------------------------------------------------------------------------
def _file_sha1(path, chunk_size=1 << 20):
    h = hashlib.sha1()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(chunk_size), b""):
            h.update(chunk)
    return h.hexdigest()[:16]


def _youtube_options(work_dir=None):
    opts = {"quiet": True, "no_warnings": True}
    node_path = shutil.which("node")
    if node_path:
        # deno 一起列出：電腦上的 Node 太舊時，yt-dlp 會改用安裝精靈附的 deno
        opts["js_runtimes"] = {"deno": {}, "node": {"path": node_path}}
    for base in (APP_HOME, os.getcwd()):
        local_cookies = os.path.join(base, "cookies.txt")
        if os.path.exists(local_cookies):
            opts["cookiefile"] = local_cookies
            break
    if work_dir:
        opts.update({
            "format": "bestaudio/best/best*[acodec!=none]",
            "outtmpl": os.path.join(work_dir, "raw_audio.%(ext)s"),
            "postprocessors": [{"key": "FFmpegExtractAudio", "preferredcodec": "wav"}],
            "postprocessor_args": ["-ar", "44100", "-ac", "2"],
        })
    return opts


def probe_source(url, uploaded_audio):
    """
    不下載、不轉檔，只取得 (歌名, 來源識別碼)。
    來源識別碼：上傳檔 = "file:<內容雜湊>"，YouTube = "youtube:<影片 ID>"。
    """
    if uploaded_audio is not None:
        title = sanitize_filename(os.path.splitext(os.path.basename(uploaded_audio))[0])
        return title, f"file:{_file_sha1(uploaded_audio)}"

    if url and url.strip():
        with yt_dlp.YoutubeDL(_youtube_options()) as ydl:
            info = ydl.extract_info(url.strip(), download=False)
        title = sanitize_filename(info.get("title", "Unknown_Song"))
        return title, f"youtube:{info.get('id') or url.strip()}"

    raise ValueError(tr("請輸入 YouTube 網址或上傳本地音訊檔案！"))


def prepare_source_wav(url, uploaded_audio, work_dir):
    """把來源轉成 44.1 kHz 立體聲 WAV，回傳檔案路徑。"""
    if uploaded_audio is not None:
        dest_wav = os.path.join(work_dir, "source.wav")
        try:
            y, sr = sf.read(uploaded_audio, dtype="float32", always_2d=True)
            y = y.T
        except Exception:
            y, sr = librosa.load(uploaded_audio, sr=None, mono=False)
            y = np.atleast_2d(y)
        if y.shape[0] == 1:
            y = np.vstack([y, y])
        y = y[:2]
        if sr != 44100:
            y = librosa.resample(y, orig_sr=sr, target_sr=44100, res_type="soxr_hq")
        sf.write(dest_wav, y.T, 44100, subtype="PCM_24")
        return dest_wav

    with yt_dlp.YoutubeDL(_youtube_options(work_dir)) as ydl:
        ydl.extract_info(url.strip(), download=True)
    dest_wav = os.path.join(work_dir, "raw_audio.wav")
    if os.path.exists(dest_wav):
        return dest_wav
    wav_candidates = [f for f in os.listdir(work_dir) if f.lower().endswith(".wav")]
    if wav_candidates:
        return os.path.join(work_dir, wav_candidates[0])
    raise FileNotFoundError(tr("YouTube 音訊下載後未找到 WAV 檔案，請確認 FFmpeg 與網址是否正常。"))


# ---------------------------------------------------------------------------
# 分離
# ---------------------------------------------------------------------------
def _pick_output(files, temp_dir, stem_tag):
    """從 audio-separator 的輸出清單中找出檔名含 (Vocals) / (Instrumental) 的那一個。"""
    for f in files:
        full_path = f if os.path.isabs(f) else os.path.join(temp_dir, os.path.basename(f))
        if f"({stem_tag})" in os.path.basename(full_path):
            return full_path
    raise RuntimeError(tr("分離結果中找不到 ({stem}) 分軌：{files}", stem=stem_tag, files=files))


@contextmanager
def _dml_ort_guard(use_gpu):
    """在 DirectML 環境暫時將 audio-separator 建立的 ORT Session 導向挑選出來的獨立顯卡。"""
    if not (use_gpu and DEVICE_PROFILE.backend == "dml"):
        yield
        return
    import onnxruntime as _ort

    dml_providers = resolve_onnx_providers(use_gpu=True)
    orig_inf = _ort.InferenceSession

    class _DmlSession(orig_inf):
        def __init__(self, path_or_bytes, sess_options=None, providers=None, **kwargs):
            if sess_options is None:
                sess_options = _ort.SessionOptions()
            sess_options.enable_mem_pattern = False
            sess_options.enable_cpu_mem_arena = False
            super().__init__(path_or_bytes, sess_options=sess_options, providers=dml_providers, **kwargs)

    _ort.InferenceSession = _DmlSession
    try:
        yield
    finally:
        _ort.InferenceSession = orig_inf


def separate_three_stems(source_wav, temp_dir, paths, use_gpu=True, device_label="", progress=None, sep_mode=DEFAULT_SEP_MODE):
    """
    兩階段三軌分離，結果寫入 paths.raw_inst / raw_main / raw_backing（未補空白的原始分軌）：
    - 輕量 (fast)：Kim_Vocal_2.onnx → UVR_MDXNET_KARA_2.onnx
    - 平衡 (balanced)：UVR-MDX-NET-Voc_FT.onnx → UVR_MDXNET_KARA_2.onnx
    - 最高精度 (quality)：BS-RoFormer → Mel-RoFormer Karaoke
    """
    mode_info = get_sep_mode_info(sep_mode)
    use_fp16 = bool(use_gpu and HAS_TORCH and torch.cuda.is_available())
    if DEVICE_PROFILE.backend == "dml" and str(sep_mode or DEFAULT_SEP_MODE).strip().lower() == "quality":
        print(f"[提示] 目前為 DirectML 環境（{DEVICE_PROFILE.adapter_name}），高品質 RoFormer 模型僅支援 CUDA，本階段將改用 CPU 執行；輕量與平衡版（ONNX）皆可使用 DirectML GPU 加速。")
    os.makedirs(paths.raw_stems_dir, exist_ok=True)

    with _dml_ort_guard(use_gpu):
        report_stage(progress, 0.15, "sep_vocals")
        sep1 = Separator(output_dir=temp_dir, model_file_dir=MODEL_DIR, output_format="WAV", use_native_fp16=use_fp16)
        sep1.load_model(model_filename=mode_info["stage1"])
        stage1_files = sep1.separate(source_wav)
        total_vocal_path = os.path.join(temp_dir, "total_vocals.wav")
        save_cached_audio(_pick_output(stage1_files, temp_dir, "Instrumental"), paths.raw_inst_target)
        shutil.move(_pick_output(stage1_files, temp_dir, "Vocals"), total_vocal_path)
        del sep1
        clear_memory()

        report_stage(progress, 0.40, "sep_karaoke")
        sep2 = Separator(output_dir=temp_dir, model_file_dir=MODEL_DIR, output_format="WAV", use_native_fp16=use_fp16)
        sep2.load_model(model_filename=mode_info["stage2"])
        stage2_files = sep2.separate(total_vocal_path)
        save_cached_audio(_pick_output(stage2_files, temp_dir, "Vocals"), paths.raw_main_target)
        save_cached_audio(_pick_output(stage2_files, temp_dir, "Instrumental"), paths.raw_backing_target)
        del sep2
        clear_memory()


def dereverb_stems_for_midi(wav_paths, temp_dir):
    """僅針對轉 MIDI 用的副本去混響（CUDA 用 .pth、DirectML 優先用 FoxJoy ONNX），原始 WAV 不受影響。"""
    results = list(wav_paths)
    active_indices = []
    for idx, p in enumerate(wav_paths):
        if p and os.path.exists(p):
            try:
                y_chk, _ = librosa.load(p, sr=16000, mono=True)
                if len(y_chk) > 0 and float(np.max(np.abs(y_chk))) >= 1e-5:
                    active_indices.append(idx)
            except Exception:
                pass

    if not active_indices:
        return results

    dereverb_dir = os.path.join(temp_dir, "dereverb_tmp")
    os.makedirs(dereverb_dir, exist_ok=True)
    dereverb_model = resolve_dereverb_model(MODEL_DIR)
    sep = None
    try:
        with _dml_ort_guard(use_gpu=True):
            sep = Separator(
                output_dir=dereverb_dir,
                model_file_dir=MODEL_DIR,
                output_format="WAV",
                output_single_stem="No Reverb",
            )
            sep.load_model(model_filename=dereverb_model)
            for idx in active_indices:
                out_files = sep.separate(wav_paths[idx])
                if out_files:
                    candidate = out_files[0]
                    if not os.path.isabs(candidate):
                        candidate = os.path.join(dereverb_dir, os.path.basename(candidate))
                    if os.path.exists(candidate):
                        results[idx] = candidate
    except Exception as exc:
        print(f"[警告] 去混響模型執行失敗，改用原分軌音訊轉 MIDI：{exc}")
    finally:
        if sep is not None:
            del sep
        clear_memory()

    return results


# ---------------------------------------------------------------------------
# 伴奏色度（調性判斷用）
# ---------------------------------------------------------------------------
CHROMA_BLOCK_SEC = 4.0


def analyze_harmonic_chroma_with_blocks(inst_wav, block_sec=CHROMA_BLOCK_SEC):
    """
    同時回傳 (全曲 12 維音級能量分布, 每 block_sec 秒一段的 12 維音級序列)，
    供全曲調性與轉調區段偵測共用；無聲時回傳 (None, [])。
    """
    y, sr = librosa.load(inst_wav, sr=22050, mono=True)
    if len(y) == 0 or float(np.max(np.abs(y))) < 1e-6:
        return None, []

    y_harm = librosa.effects.harmonic(y, margin=3.0)
    if float(np.max(np.abs(y_harm))) < 1e-6:
        y_harm = y

    try:
        tuning = float(librosa.estimate_tuning(y=y_harm, sr=sr))
    except Exception:
        tuning = 0.0

    hop = 512
    c_cens = librosa.feature.chroma_cens(y=y_harm, sr=sr, hop_length=hop, tuning=tuning)
    c_cqt = librosa.feature.chroma_cqt(y=y_harm, sr=sr, hop_length=hop, tuning=tuning)

    v_cens = np.sum(c_cens, axis=1)
    v_cqt = np.sum(c_cqt, axis=1)
    v_cens = v_cens / (np.sum(v_cens) + 1e-9)
    v_cqt = v_cqt / (np.sum(v_cqt) + 1e-9)
    global_chroma = [float(v) for v in (0.65 * v_cens + 0.35 * v_cqt)]

    step_f = max(1, int(round(block_sec * sr / hop)))
    n_f = min(c_cens.shape[1], c_cqt.shape[1])
    blocks = []
    for a in range(0, n_f, step_f):
        b = min(n_f, a + step_f)
        if b - a < max(1, step_f // 4):
            continue
        bc = np.sum(c_cens[:, a:b], axis=1)
        bq = np.sum(c_cqt[:, a:b], axis=1)
        tot_q = float(np.sum(bq))
        if tot_q < 1e-6:
            blocks.append([0.0] * 12)
        else:
            vec = 0.65 * bc / (np.sum(bc) + 1e-9) + 0.35 * bq / (tot_q + 1e-9)
            blocks.append([round(float(v), 5) for v in vec])
    return global_chroma, blocks


def analyze_harmonic_chroma(inst_wav):
    """回傳伴奏的 12 維音級能量分布（加總為 1），無聲時回傳 None。"""
    global_chroma, _ = analyze_harmonic_chroma_with_blocks(inst_wav)
    return global_chroma

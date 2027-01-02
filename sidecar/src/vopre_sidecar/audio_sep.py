"""
音訊來源、三軌分離與去混響：
- 來源識別（YouTube 影片 ID / 上傳檔案內容雜湊），供快取與流水編號使用
- 下載或轉檔成 44.1 kHz 立體聲 WAV
- 第一階段 BS-RoFormer 拆「全人聲 / 伴奏」，第二階段 Mel-RoFormer Karaoke 拆「主唱 / 和聲」
- 轉 MIDI 用的去混響副本（可關閉、可選模型）
- 伴奏的諧波色度（給調性判斷用）
"""
import hashlib
import os
import re
import shutil
from contextlib import contextmanager

import librosa
import numpy as np
import soundfile as sf
import yt_dlp
from audio_separator.separator import Separator

from .config import (
    APP_HOME,
    DEFAULT_DEREVERB,
    DEFAULT_SEP_MODE,
    DEVICE_PROFILE,
    HAS_TORCH,
    MODEL_DIR,
    clear_memory,
    get_sep_mode_info,
)
from .device_utils import resolve_onnx_providers
from .local_models import use_local_models
from .models import DRY_STEMS
from .progress import StepProgress, report_stage, separator_progress
from .song_cache import is_plain_name, save_cached_audio
from .song_title import pick_name
from .stem_fission import use_stem_fission
from .user_errors import UserError

if HAS_TORCH:
    import torch


def sanitize_filename(name):
    cleaned = re.sub(r'[\\/*?:"<>|]', "_", name).strip()
    if os.name == "nt":
        cleaned = cleaned.rstrip(". ")  # Windows 建立資料夾時會拿掉結尾的點與空白，歌名就和資料夾對不起來
    return cleaned if is_plain_name(cleaned) else "Untitled_Song"


# ---------------------------------------------------------------------------
# 來源
# ---------------------------------------------------------------------------
def _file_sha1(path, chunk_size=1 << 20):
    h = hashlib.sha1()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(chunk_size), b""):
            h.update(chunk)
    return h.hexdigest()[:16]


def _js_runtimes():
    """
    YouTube 的 JS 驗證要有 JS 執行環境。優先用環境裡附的 deno（yt-dlp[deno] 裝的），
    沒有的話再用電腦上的 deno / Node。
    """
    runtimes = {}
    try:
        import deno

        runtimes["deno"] = {"path": deno.find_deno_bin()}
    except (ImportError, FileNotFoundError, OSError):
        system_deno = shutil.which("deno")
        if system_deno:
            runtimes["deno"] = {"path": system_deno}
    node_path = shutil.which("node")
    if node_path:
        runtimes["node"] = {"path": node_path}
    return runtimes


def _youtube_options(work_dir=None):
    # noplaylist：連結同時帶影片和播放清單（watch?v=…&list=…）時只抓那一支影片
    opts = {"quiet": True, "no_warnings": True, "noplaylist": True}
    runtimes = _js_runtimes()
    if runtimes:
        opts["js_runtimes"] = runtimes
    local_cookies = os.path.join(APP_HOME, "cookies.txt")
    if os.path.exists(local_cookies):
        opts["cookiefile"] = local_cookies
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
        # extract_flat：貼到整個播放清單時只讀清單本身，不必逐支解析就能馬上擋下
        with yt_dlp.YoutubeDL({**_youtube_options(), "extract_flat": "in_playlist", "playlistend": 1}) as ydl:
            info = ydl.extract_info(url.strip(), download=False)
        if info.get("_type") == "playlist":
            raise UserError("error.playlist_link")
        raw_name = sanitize_filename(info.get("title", "Unknown_Song"))
        source_id = f"youtube:{info.get('id') or url.strip()}"
        return pick_name(info, raw_name, source_id, sanitize_filename), source_id

    raise UserError("error.no_source")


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
    raise UserError("error.youtube_no_wav")


# ---------------------------------------------------------------------------
# 分離
# ---------------------------------------------------------------------------
class ModelFileMissing(Exception):
    """audio-separator wanted to download a file. The app downloads models (models.catalog), never the sidecar."""


def _separator(**kwargs):
    """
    A Separator that only uses files already in MODEL_DIR. load_model() normally downloads whatever
    is missing (the model, its yaml config, UVR's JSON lists); here that raises ModelFileMissing instead.
    Not a RuntimeError, so download_file_from_first_available doesn't swallow it and try the next URL.
    """
    sep = Separator(model_file_dir=MODEL_DIR, **kwargs)

    def offline(url, output_path, verify_checksum=False):
        if os.path.isfile(output_path):
            if not verify_checksum or sep.verify_model_file_checksum(output_path):
                return
            raise ModelFileMissing(f"{output_path} does not match its published SHA-256; download it again")
        raise ModelFileMissing(f"model file not installed: {output_path} (from {url})")

    sep.download_file_if_not_exists = offline
    use_local_models(sep)
    use_stem_fission(sep)
    return sep


# audio-separator names each output "<input>_(<stem>)_<model>.<ext>", the stem coming from the
# model (its yaml `instruments`, or UVR's primary stem and its complement): "Vocals",
# "Instrumental", "Other", "No Vocals"... Both steps keep the vocal one and take the single other
# output as the rest:
# - step 1 (song): vocals + instrumental.
# - step 2 (karaoke / BVE models): every karaoke model audio-separator lists labels the lead vocal
#   "Vocals" and the rest (backing vocals) "Instrumental": MDX / VR karaoke models through UVR's
#   primary stem, the RoFormer ones through `instruments: [Vocals, Instrumental]` in their yaml.
_STEM_TAG = re.compile(r"_\(([^()]+)\)_[^()]*$")
_VOCAL_TAGS = {
    "vocals": ("vocals", "vocal"),
    "karaoke": ("vocals", "vocal", "lead vocals", "lead_only", "lead"),
}


def _stem_tag(path):
    match = _STEM_TAG.search(os.path.splitext(os.path.basename(path))[0])
    return match.group(1).strip().lower() if match else None


def _pick_output(files, temp_dir, step, model):
    """
    (vocal output, the other output) from what audio-separator wrote for `step` ("vocals" or
    "karaoke"). Raises UserError naming the files when the model didn't produce exactly one
    vocal output and one other output.
    """
    full = [f if os.path.isabs(f) else os.path.join(temp_dir, os.path.basename(f)) for f in files]
    vocal = [p for p in full if _stem_tag(p) in _VOCAL_TAGS[step]]
    rest = [p for p in full if p not in vocal]
    if len(vocal) != 1 or len(rest) != 1:
        names = ", ".join(os.path.basename(p) for p in full) or "-"
        raise UserError("error.sep_outputs", model=model, files=names)
    return vocal[0], rest[0]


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


def _load_stereo_44k(path):
    """載入音訊為 (2, N) float32、44.1 kHz。"""
    try:
        y, sr = sf.read(path, dtype="float32", always_2d=True)
        y = y.T
    except Exception:
        y, sr = librosa.load(path, sr=None, mono=False)
        y = np.atleast_2d(y).astype(np.float32, copy=False)
    if y.shape[0] == 1:
        y = np.vstack([y, y])
    y = y[:2]
    if sr != 44100:
        y = librosa.resample(y, orig_sr=sr, target_sr=44100, res_type="soxr_hq").astype(np.float32, copy=False)
    return y


def align_and_subtract_inst(source_wav, inst_file, work_dir):
    """
    將原作者提供的高音質伴奏對齊到 source_wav 的時間軸，並回傳 (aligned_inst_wav, subtracted_wav)。
    - aligned_inst_wav：保持原作者原始音質與音量，只做平移與補零／裁切，對齊 source_wav。
    - subtracted_wav：source_wav 減去經最小平方法音量匹配後的伴奏，供去人聲模型進一步清理殘留。
    """
    src = _load_stereo_44k(source_wav)
    inst = _load_stereo_44k(inst_file)
    src_len = src.shape[1]
    inst_len = inst.shape[1]

    if src_len == 0 or inst_len == 0:
        raise ValueError("音訊檔案長度為 0")

    src_m = np.mean(src, axis=0)
    inst_m = np.mean(inst, axis=0)

    # 粗略對齊：降採樣 4 倍用 FFT 互相關
    dec = 4
    s_d = src_m[::dec]
    i_d = inst_m[::dec]
    n_fft = 1 << (len(s_d) + len(i_d) - 1).bit_length()
    cc = np.fft.irfft(np.fft.rfft(s_d, n_fft) * np.conj(np.fft.rfft(i_d, n_fft)), n_fft)
    peak = int(np.argmax(cc))
    if peak >= n_fft // 2:
        peak -= n_fft
    lag_coarse = peak * dec

    # 精細對齊：在 ±16 sample 範圍內搜尋最佳偏移
    best_lag = lag_coarse
    best_score = -float("inf")
    for lag in range(lag_coarse - 16, lag_coarse + 17):
        s_start = max(0, lag)
        i_start = max(0, -lag)
        overlap = min(src_len - s_start, inst_len - i_start)
        if overlap <= 0:
            continue
        score = float(np.dot(src_m[s_start : s_start + overlap], inst_m[i_start : i_start + overlap]))
        if score > best_score:
            best_score = score
            best_lag = lag

    aligned = np.zeros_like(src)
    s_start = max(0, best_lag)
    i_start = max(0, -best_lag)
    overlap = min(src_len - s_start, inst_len - i_start)
    if overlap > 0:
        aligned[:, s_start : s_start + overlap] = inst[:, i_start : i_start + overlap]

    # 最小平方法匹配音量後相減
    denom = float(np.sum(aligned * aligned))
    if denom > 1e-8:
        alpha = float(np.sum(src * aligned)) / denom
        alpha = float(np.clip(alpha, 0.1, 4.0))
    else:
        alpha = 1.0
    subtracted = np.clip(src - alpha * aligned, -1.0, 1.0)

    aligned_inst_wav = os.path.join(work_dir, "aligned_inst.wav")
    subtracted_wav = os.path.join(work_dir, "subtracted_source.wav")
    sf.write(aligned_inst_wav, aligned.T, 44100, subtype="PCM_24")
    sf.write(subtracted_wav, subtracted.T, 44100, subtype="PCM_24")
    print(f"[伴奏對齊] lag={best_lag} samples ({best_lag / 44100.0:.3f}s), gain={alpha:.3f}")
    return aligned_inst_wav, subtracted_wav


def separate_three_stems(source_wav, temp_dir, paths, use_gpu=True, device_label="", progress=None, sep_info=None,
                         inst_file=None):
    """
    兩階段三軌分離，結果以無損 FLAC 寫入 paths.raw_*_target（未補空白的原始分軌）。
    若提供 inst_file（原作者高音質伴奏），會先對齊 source_wav 並直接存成 raw_inst_target，
    再將相減後的音訊送進第一步去人聲模型清理殘留，提升人聲分離品質。
    sep_info 是 config.resolve_sep_mode() 的結果（預設輕量版）：
    - 輕量（fast）：Kim_Vocal_2.onnx → UVR_MDXNET_KARA_2.onnx
    - 平衡（balanced）：UVR-MDX-NET-Voc_FT.onnx → BS-RoFormer Karaoke (anvuew)
    - 最高精度（quality）：BS-RoFormer Leap Xe → MelBand RoFormer Karaoke (Gabox)
    - 自訂（custom）：使用者選的第一步（人聲）與第二步（Karaoke）模型
    """
    mode_info = sep_info or get_sep_mode_info(DEFAULT_SEP_MODE)
    use_fp16 = bool(use_gpu and HAS_TORCH and torch.cuda.is_available())
    os.makedirs(paths.raw_stems_dir, exist_ok=True)

    stage1_input = source_wav
    if inst_file:
        aligned_inst_wav, subtracted_wav = align_and_subtract_inst(source_wav, inst_file, temp_dir)
        save_cached_audio(aligned_inst_wav, paths.raw_inst_target)
        stage1_input = subtracted_wav

    with _dml_ort_guard(use_gpu):
        report_stage(progress, "sep_vocals")
        sep1 = _separator(output_dir=temp_dir, output_format="WAV", use_native_fp16=use_fp16)
        sep1.load_model(model_filename=mode_info["stage1"])
        with separator_progress(StepProgress(progress, "sep_vocals")):
            stage1_files = sep1.separate(stage1_input)
        total_vocal_path = os.path.join(temp_dir, "total_vocals.wav")
        vocals, instrumental = _pick_output(stage1_files, temp_dir, "vocals", mode_info["stage1"])
        if not inst_file:
            save_cached_audio(instrumental, paths.raw_inst_target)
        shutil.move(vocals, total_vocal_path)
        del sep1
        clear_memory()

        report_stage(progress, "sep_karaoke")
        sep2 = _separator(output_dir=temp_dir, output_format="WAV", use_native_fp16=use_fp16)
        sep2.load_model(model_filename=mode_info["stage2"])
        with separator_progress(StepProgress(progress, "sep_karaoke")):
            stage2_files = sep2.separate(total_vocal_path)
        lead, backing = _pick_output(stage2_files, temp_dir, "karaoke", mode_info["stage2"])
        save_cached_audio(lead, paths.raw_main_target)
        save_cached_audio(backing, paths.raw_backing_target)
        del sep2
        clear_memory()


def _pick_dry_output(files, out_dir, model):
    """The dry output of a de-reverb model (its stem tag is one of DRY_STEMS)."""
    full = [f if os.path.isabs(f) else os.path.join(out_dir, os.path.basename(f)) for f in files]
    dry = [p for p in full if _stem_tag(p) in DRY_STEMS]
    if len(dry) != 1:
        names = ", ".join(os.path.basename(p) for p in full) or "-"
        raise UserError("error.sep_outputs", model=model, files=names)
    return dry[0]


def dereverb_stems_for_midi(wav_paths, temp_dir, model=DEFAULT_DEREVERB, step=None, use_gpu=True):
    """
    De-reverbed copies of the stems MIDI is made from; the original WAVs stay as they are.
    Silent or missing stems are returned unchanged. A model that fails raises: the user chose it.
    step: a progress.StepProgress for the "dereverb" stage, or None.
    """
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

    # Outputs are named after the input ("<input>_(<stem>)_<model>"); the stems have different names
    dereverb_dir = os.path.join(temp_dir, "dereverb_tmp")
    os.makedirs(dereverb_dir, exist_ok=True)
    sep = None
    try:
        with _dml_ort_guard(use_gpu):
            sep = _separator(output_dir=dereverb_dir, output_format="WAV")
            sep.load_model(model_filename=model)
            count = len(active_indices)
            for n, idx in enumerate(active_indices):
                stem_step = step.sub(n / count, (n + 1) / count) if step is not None else None
                with separator_progress(stem_step):
                    files = sep.separate(wav_paths[idx])
                results[idx] = _pick_dry_output(files, dereverb_dir, model)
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


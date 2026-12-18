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

import librosa
import numpy as np
import soundfile as sf
import yt_dlp
from audio_separator.separator import Separator

from .config import (
    APP_HOME,
    DEFAULT_DEREVERB,
    DEFAULT_SEP_MODE,
    HAS_TORCH,
    MODEL_DIR,
    clear_memory,
    get_sep_mode_info,
)
from .i18n import tr
from .models import DRY_STEMS
from .progress import StepProgress, report_stage, separator_progress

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
        opts["js_runtimes"] = {"node": {"path": node_path}}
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
        with yt_dlp.YoutubeDL(_youtube_options()) as ydl:
            info = ydl.extract_info(url.strip(), download=False)
        title = sanitize_filename(info.get("title", "Unknown_Song"))
        return title, f"youtube:{info.get('id') or url.strip()}"

    raise ValueError(tr("error.no_source"))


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
    raise FileNotFoundError(tr("error.youtube_no_wav"))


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
    "karaoke"). Raises RuntimeError naming the files when the model didn't produce exactly one
    vocal output and one other output.
    """
    full = [f if os.path.isabs(f) else os.path.join(temp_dir, os.path.basename(f)) for f in files]
    vocal = [p for p in full if _stem_tag(p) in _VOCAL_TAGS[step]]
    rest = [p for p in full if p not in vocal]
    if len(vocal) != 1 or len(rest) != 1:
        names = tr("punct.list_separator").join(os.path.basename(p) for p in full) or "-"
        raise RuntimeError(tr("error.sep_outputs", model=model, files=names))
    return vocal[0], rest[0]


def separate_three_stems(source_wav, temp_dir, paths, use_gpu=True, device_label="", progress=None, sep_info=None):
    """
    兩階段三軌分離，結果寫入 paths.raw_inst / raw_main / raw_backing（未補空白的原始分軌）。
    sep_info 是 config.resolve_sep_mode() 的結果（預設效能版）：
    - 效能版（fast）：Kim_Vocal_2.onnx → UVR_MDXNET_KARA_2.onnx
    - 品質版（quality）：BS-RoFormer → Mel-RoFormer Karaoke
    - 自訂（custom）：使用者選的第一步（人聲）與第二步（Karaoke）模型
    """
    mode_info = sep_info or get_sep_mode_info(DEFAULT_SEP_MODE)
    use_fp16 = bool(use_gpu and HAS_TORCH and torch.cuda.is_available())
    os.makedirs(paths.raw_stems_dir, exist_ok=True)

    report_stage(progress, "sep_vocals")
    sep1 = _separator(output_dir=temp_dir, output_format="WAV", use_native_fp16=use_fp16)
    sep1.load_model(model_filename=mode_info["stage1"])
    with separator_progress(StepProgress(progress, "sep_vocals")):
        stage1_files = sep1.separate(source_wav)
    total_vocal_path = os.path.join(temp_dir, "total_vocals.wav")
    vocals, instrumental = _pick_output(stage1_files, temp_dir, "vocals", mode_info["stage1"])
    shutil.move(instrumental, paths.raw_inst)
    shutil.move(vocals, total_vocal_path)
    del sep1
    clear_memory()

    report_stage(progress, "sep_karaoke")
    sep2 = _separator(output_dir=temp_dir, output_format="WAV", use_native_fp16=use_fp16)
    sep2.load_model(model_filename=mode_info["stage2"])
    with separator_progress(StepProgress(progress, "sep_karaoke")):
        stage2_files = sep2.separate(total_vocal_path)
    lead, backing = _pick_output(stage2_files, temp_dir, "karaoke", mode_info["stage2"])
    shutil.move(lead, paths.raw_main)
    shutil.move(backing, paths.raw_backing)
    del sep2
    clear_memory()


def _pick_dry_output(files, out_dir, model):
    """The dry output of a de-reverb model (its stem tag is one of DRY_STEMS)."""
    full = [f if os.path.isabs(f) else os.path.join(out_dir, os.path.basename(f)) for f in files]
    dry = [p for p in full if _stem_tag(p) in DRY_STEMS]
    if len(dry) != 1:
        names = tr("punct.list_separator").join(os.path.basename(p) for p in full) or "-"
        raise RuntimeError(tr("error.sep_outputs", model=model, files=names))
    return dry[0]


def dereverb_stems_for_midi(wav_paths, temp_dir, model=DEFAULT_DEREVERB, step=None):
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
def analyze_harmonic_chroma(inst_wav):
    """
    回傳伴奏的 12 維音級能量分布（加總為 1），無聲時回傳 None。
    先估計整首的音準偏移（例如整體降了 20 cents），避免色度落在兩個半音之間。
    """
    y, sr = librosa.load(inst_wav, sr=22050, mono=True)
    if len(y) == 0 or float(np.max(np.abs(y))) < 1e-6:
        return None

    y_harm = librosa.effects.harmonic(y, margin=3.0)
    if float(np.max(np.abs(y_harm))) < 1e-6:
        y_harm = y

    try:
        tuning = float(librosa.estimate_tuning(y=y_harm, sr=sr))
    except Exception:
        tuning = 0.0

    v_cens = np.sum(librosa.feature.chroma_cens(y=y_harm, sr=sr, tuning=tuning), axis=1)
    v_cqt = np.sum(librosa.feature.chroma_cqt(y=y_harm, sr=sr, tuning=tuning), axis=1)
    v_cens = v_cens / (np.sum(v_cens) + 1e-9)
    v_cqt = v_cqt / (np.sum(v_cqt) + 1e-9)
    return [float(v) for v in (0.65 * v_cens + 0.35 * v_cqt)]

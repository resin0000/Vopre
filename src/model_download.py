"""主程式內安裝模型：找出缺少的檔案，下載時回報進度並可取消。"""
import os
import shutil
import tempfile
import zipfile

import requests

from config import (
    BEAT_THIS_CHECKPOINT,
    DEREVERB_MODEL_NAME,
    DEREVERB_ONNX_MODEL_NAME,
    MODEL_DIR,
    get_sep_mode_info,
    resolve_dereverb_model,
)
from game_engine import ensure_game_model, is_game_model_installed
from lyric_pipeline import (
    KASHI_G2P_DIRNAME,
    PINYIN_ASR_DIRNAME,
    ROMAJI_ASR_DIRNAME,
    TIFA_DIRNAME,
)
from uvr_models import copy_from_uvr

# 約略大小（MB），只用於下載前的提示
_SIZE_MB = {
    "Kim_Vocal_2.onnx": 67,
    "UVR-MDX-NET-Voc_FT.onnx": 67,
    "UVR_MDXNET_KARA_2.onnx": 53,
    "model_bs_roformer_ep_317_sdr_12.9755.ckpt": 610,
    "bs_roformer_karaoke_anvuew.ckpt": 204,
    DEREVERB_MODEL_NAME: 213,
    DEREVERB_ONNX_MODEL_NAME: 67,
    "beat_this": 77,
    "game:small": 44,
    "game:medium": 171,
    "game:large": 345,
    "lyric:tifa": 144,
    "lyric:pinyin_asr": 168,
    "lyric:romaji_asr": 168,
    "lyric:kashi_g2p": 135,
}

_LYRIC_ARCHIVE_SPECS = {
    "lyric:tifa": {
        "folder": TIFA_DIRNAME,
        "url": "https://github.com/openvpi/TIFA/releases/download/v1.0.0/TIFA-1.0.zip",
        "required": ("config.json", "vocabulary.json", "spectrogram.onnx", "prepare.onnx", "score.onnx", "select.onnx", "model.onnx"),
        "pt_required": ("config.yaml", "vocabulary.json", "model.pt"),
    },
    "lyric:pinyin_asr": {
        "folder": PINYIN_ASR_DIRNAME,
        "url": "https://github.com/Xiantaidu/PinyinASR/releases/download/v1.0.0/model_onnx.zip",
        "any_onnx": ("model_fp16_dynb.onnx", "model_fp16.onnx", "model.onnx"),
        "any_vocab": ("pinyin_vocab.json", "phoneme_vocab.json"),
    },
    "lyric:romaji_asr": {
        "folder": ROMAJI_ASR_DIRNAME,
        "url": "https://github.com/Xiantaidu/RomajiASR/releases/download/v1.0.0/model_onnx.zip",
        "required": ("model.onnx", "phoneme_vocab.json"),
    },
}

_LYRIC_DIRECT_SPECS = {
    "lyric:kashi_g2p": {
        "folder": KASHI_G2P_DIRNAME,
        "files": (
            ("model.onnx", "https://github.com/Xiantaidu/kashi-g2p/releases/download/v1.1.0/model.onnx"),
            ("lexicon.txz", "https://github.com/Xiantaidu/kashi-g2p/releases/download/v1.1.0/lexicon.txz"),
        ),
    },
}


class DownloadCancelled(Exception):
    pass


def _is_lyric_item_installed(item):
    if item in _LYRIC_ARCHIVE_SPECS:
        spec = _LYRIC_ARCHIVE_SPECS[item]
        d = os.path.join(MODEL_DIR, spec["folder"])
        if "required" in spec:
            return all(os.path.isfile(os.path.join(d, fn)) for fn in spec["required"])
        return (
            any(os.path.isfile(os.path.join(d, fn)) for fn in spec["any_onnx"])
            and any(os.path.isfile(os.path.join(d, fn)) for fn in spec["any_vocab"])
        )
    if item in _LYRIC_DIRECT_SPECS:
        spec = _LYRIC_DIRECT_SPECS[item]
        d = os.path.join(MODEL_DIR, spec["folder"])
        return all(os.path.isfile(os.path.join(d, fn)) for fn, _ in spec["files"])
    return False


def _installed(item):
    if item.startswith("game:"):
        return is_game_model_installed(MODEL_DIR, item[5:])
    if item.startswith("lyric:"):
        return _is_lyric_item_installed(item)
    if item == "beat_this":
        return os.path.isfile(BEAT_THIS_CHECKPOINT)
    return os.path.isfile(os.path.join(MODEL_DIR, item))


def still_missing(items):
    return [item for item in items if not _installed(item)]


def missing_files(sep_mode=None, game_size=None, shared=False, lyric_lang=None):
    """指定方案還缺哪些項目。shared=True 時一併檢查去混響與拍點模型；lyric_lang 可為 'zh' | 'ja'。"""
    items = []
    if sep_mode:
        info = get_sep_mode_info(sep_mode)
        items += [info["stage1"], info["stage2"]]
    if game_size:
        items.append(f"game:{game_size}")
    if shared:
        items += [resolve_dereverb_model(MODEL_DIR), "beat_this"]
    if lyric_lang:
        lang = str(lyric_lang).strip().lower()
        if lang == "zh":
            items += ["lyric:pinyin_asr", "lyric:tifa"]
        elif lang == "ja":
            items += ["lyric:romaji_asr", "lyric:kashi_g2p", "lyric:tifa"]
    return still_missing(items)


def format_size(items):
    total = sum(_SIZE_MB.get(item, 0) for item in items)
    return f"{total / 1024:.1f} GB" if total >= 1000 else f"{total} MB"


def _fetch(url, path, on_progress, cancel_event):
    partial = f"{path}.{os.getpid()}.partial"
    try:
        with requests.get(url, stream=True, timeout=60) as response:
            response.raise_for_status()
            total = int(response.headers.get("content-length", 0))
            done = 0
            with open(partial, "wb") as out:
                for chunk in response.iter_content(chunk_size=1 << 18):
                    if cancel_event.is_set():
                        raise DownloadCancelled
                    out.write(chunk)
                    done += len(chunk)
                    on_progress(done, total)
        os.replace(partial, path)
    finally:
        if os.path.exists(partial):
            os.remove(partial)


def _safe_extract_zip(zip_path, dest_dir):
    dest_real = os.path.realpath(dest_dir)
    with zipfile.ZipFile(zip_path, "r") as zf:
        for info in zf.infolist():
            target = os.path.realpath(os.path.join(dest_dir, info.filename))
            if not (target == dest_real or target.startswith(dest_real + os.sep)):
                raise RuntimeError(f"壓縮檔包含不安全路徑：{info.filename}")
        zf.extractall(dest_dir)


def _find_extracted_lyric_dir(extract_dir, spec):
    for cur_dir, _, files in os.walk(extract_dir):
        fset = set(files)
        if "required" in spec:
            if all(fn in fset for fn in spec["required"]):
                return cur_dir, False
        elif any(fn in fset for fn in spec["any_onnx"]) and any(fn in fset for fn in spec["any_vocab"]):
            return cur_dir, False
    if "pt_required" in spec:
        for cur_dir, _, files in os.walk(extract_dir):
            if all(fn in set(files) for fn in spec["pt_required"]):
                return cur_dir, True
    return None, False


def _download_lyric_item(item, on_progress, cancel_event):
    if item in _LYRIC_DIRECT_SPECS:
        spec = _LYRIC_DIRECT_SPECS[item]
        target_dir = os.path.join(MODEL_DIR, spec["folder"])
        os.makedirs(target_dir, exist_ok=True)
        for fname, url in spec["files"]:
            dst = os.path.join(target_dir, fname)
            if not os.path.isfile(dst):
                _fetch(url, dst, on_progress, cancel_event)
        return

    spec = _LYRIC_ARCHIVE_SPECS[item]
    dest_dir = os.path.join(MODEL_DIR, spec["folder"])
    tmp_dir = tempfile.mkdtemp(prefix="lyric_dl_", dir=MODEL_DIR)
    zip_path = os.path.join(tmp_dir, f"{spec['folder']}.zip")
    extract_dir = os.path.join(tmp_dir, "extracted")
    try:
        _fetch(spec["url"], zip_path, on_progress, cancel_event)
        os.makedirs(extract_dir, exist_ok=True)
        _safe_extract_zip(zip_path, extract_dir)
        found, needs_pt_export = _find_extracted_lyric_dir(extract_dir, spec)
        if not found:
            raise RuntimeError(f"下載的歌詞模型壓縮檔缺少必要檔案：{spec['folder']}")
        if needs_pt_export:
            from lyric_vendor.TiFA.torch_export import export_tifa_pt_to_onnx

            onnx_dir = os.path.join(tmp_dir, "onnx_bundle")
            export_tifa_pt_to_onnx(found, onnx_dir)
            if cancel_event.is_set():
                raise DownloadCancelled
            found = onnx_dir
        if os.path.exists(dest_dir):
            shutil.rmtree(dest_dir, ignore_errors=True)
        shutil.move(found, dest_dir)
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)


def download(items, on_progress, cancel_event):
    """依序下載；on_progress(已下載位元組, 總位元組) 以目前這個檔案為單位。"""
    os.makedirs(MODEL_DIR, exist_ok=True)
    separator = None
    for item in still_missing(items):
        if cancel_event.is_set():
            raise DownloadCancelled
        on_progress(0, 0)
        if item.startswith("game:"):
            def report(done, total):
                if cancel_event.is_set():
                    raise DownloadCancelled
                on_progress(done, total)

            try:
                ensure_game_model(MODEL_DIR, item[5:], on_progress=report)
            except RuntimeError:
                if cancel_event.is_set():
                    raise DownloadCancelled from None
                raise
        elif item.startswith("lyric:"):
            _download_lyric_item(item, on_progress, cancel_event)
        elif item == "beat_this":
            from beat_this.inference import CHECKPOINT_URL

            _fetch(f"{CHECKPOINT_URL}/final0.ckpt", BEAT_THIS_CHECKPOINT, on_progress, cancel_event)
        else:
            if separator is None:
                from audio_separator.separator import Separator

                separator = Separator(model_file_dir=MODEL_DIR)

                def fetch_one(url, output_path, verify_checksum=False):
                    if os.path.isfile(output_path):
                        return
                    _fetch(url, output_path, on_progress, cancel_event)

                # 沿用 audio-separator 的下載來源清單，只換掉實際抓檔的函式
                separator.download_file_if_not_exists = fetch_one
            copy_from_uvr(item, MODEL_DIR)  # 有現成的就不下載；設定檔仍由下一行補齊
            separator.download_model_files(item)

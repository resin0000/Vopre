"""主程式內安裝模型：找出缺少的檔案，下載時回報進度並可取消。"""
import os

import requests

from config import BEAT_THIS_CHECKPOINT, DEREVERB_MODEL_NAME, MODEL_DIR, get_sep_mode_info
from game_engine import ensure_game_model, is_game_model_installed
from uvr_models import copy_from_uvr

# 約略大小（MB），只用於下載前的提示
_SIZE_MB = {
    "Kim_Vocal_2.onnx": 67,
    "UVR_MDXNET_KARA_2.onnx": 53,
    "model_bs_roformer_ep_317_sdr_12.9755.ckpt": 610,
    "bs_roformer_karaoke_anvuew.ckpt": 204,
    DEREVERB_MODEL_NAME: 213,
    "beat_this": 77,
    "game:small": 44,
    "game:medium": 171,
    "game:large": 345,
}


class DownloadCancelled(Exception):
    pass


def _installed(item):
    if item.startswith("game:"):
        return is_game_model_installed(MODEL_DIR, item[5:])
    if item == "beat_this":
        return os.path.isfile(BEAT_THIS_CHECKPOINT)
    return os.path.isfile(os.path.join(MODEL_DIR, item))


def still_missing(items):
    return [item for item in items if not _installed(item)]


def missing_files(sep_mode=None, game_size=None, shared=False):
    """指定方案還缺哪些項目。shared=True 時一併檢查去混響與拍點模型。"""
    items = []
    if sep_mode:
        info = get_sep_mode_info(sep_mode)
        items += [info["stage1"], info["stage2"]]
    if game_size:
        items.append(f"game:{game_size}")
    if shared:
        items += [DEREVERB_MODEL_NAME, "beat_this"]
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

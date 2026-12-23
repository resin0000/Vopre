"""
把常見的失敗換成使用者看得懂的訊息。
原始錯誤仍在 traceback 裡（App 的「詳細」和記錄檔看得到）。
"""
import errno
import os
import shutil

from .i18n import tr

# 開始工作前要求的最少可用空間；一首歌的分軌、快取、工程檔加影片大約幾百 MB
MIN_FREE_BYTES = 1024**3


class UserError(ValueError):
    """訊息本身就是寫給使用者看的錯誤。"""


# (yt-dlp 訊息裡的片段, 我們的訊息鍵)；由上往下比對
_DOWNLOAD_HINTS = (
    (("private video",), "error.download.private"),
    (("confirm your age", "age-restricted"), "error.download.age"),
    (("not a bot",), "error.download.bot"),
    (("members-only", "members only", "join this channel"), "error.download.members"),
    (("not available in your country", "geo restriction", "geo-restricted"), "error.download.region"),
    (("video unavailable", "has been removed", "no longer available"), "error.download.unavailable"),
    (("unsupported url", "is not a valid url"), "error.download.unsupported"),
    (("getaddrinfo", "timed out", "connection", "network is unreachable", "temporary failure"), "error.download.network"),
)


def friendly_message(exc):
    """看得懂的錯誤訊息；認不出來的回傳 None，照原樣回報。"""
    if isinstance(exc, UserError):
        return str(exc)
    if isinstance(exc, OSError) and exc.errno == errno.ENOSPC:
        return tr("error.disk_full")
    # 用類別名稱判斷，不必為此載入 yt-dlp
    if type(exc).__name__ in ("DownloadError", "ExtractorError"):
        text = str(exc).lower()
        for needles, key in _DOWNLOAD_HINTS:
            if any(needle in text for needle in needles):
                return tr(key)
        return tr("error.download.other")
    return None


def _existing_parent(path):
    path = os.path.abspath(path)
    while not os.path.exists(path) and os.path.dirname(path) != path:
        path = os.path.dirname(path)
    return path


def require_free_space(*folders):
    """任何一個要寫入的位置空間不夠就在開始前擋下，免得處理到一半才失敗。"""
    for folder in folders:
        if not folder:
            continue
        try:
            free = shutil.disk_usage(_existing_parent(folder)).free
        except OSError:
            continue  # 查不到就讓工作照常進行
        if free < MIN_FREE_BYTES:
            raise UserError(tr("error.disk_low", drive=os.path.splitdrive(os.path.abspath(folder))[0] or folder,
                               free=f"{free / 1024**3:.1f}"))

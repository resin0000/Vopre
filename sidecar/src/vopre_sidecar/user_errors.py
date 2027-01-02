"""
把常見的失敗換成使用者看得懂的訊息。
原始錯誤仍在 traceback 裡（App 的「詳細」和記錄檔看得到）。
"""
import errno
import os
import shutil

from .i18n import tr

# 開始工作前要求的最少可用空間（GB）；一首歌的分軌、快取、工程檔加影片大約幾百 MB
MIN_FREE_GB = 1
DUET_MIN_FREE_GB = 2  # 對唱分離多出兩位歌手的中間檔和四軌，六分鐘的歌光暫存檔就要 1.3 GB


class UserError(ValueError):
    """寫給使用者看的錯誤。只記訊息鍵與參數，str() 才依當時的語言產生文字，所以每種語言都拿得到。"""

    def __init__(self, key, **values):
        super().__init__(key)
        self.key = key
        self.values = values

    def __str__(self):
        return tr(self.key, **self.values)


# (yt-dlp 訊息裡的片段, 我們的訊息鍵)；由上往下比對
_DOWNLOAD_HINTS = (
    # yt-dlp 把寫檔失敗也包成 DownloadError，只剩文字（中文 Windows 的 WinError 訊息是中文，所以也比對代碼）
    (("no space left on device", "winerror 112"), "error.disk_full"),
    (("private video", "video is private"), "error.download.private"),
    (("confirm your age", "age-restricted"), "error.download.age"),
    (("not a bot", "captcha challenge"), "error.download.bot"),
    (("rate-limited", "http error 429"), "error.download.rate_limited"),
    (("members-only", "members only", "join this channel"), "error.download.members"),
    # yt-dlp 對所有地區限制錯誤都會附上 "You might want to use a VPN"
    (("in your country", "geo restriction", "geo-restricted", "use a vpn"), "error.download.region"),
    # YouTube 的原因常以 "Video unavailable. " 開頭，所以要排在上面幾種之後
    (("video unavailable", "has been removed", "no longer available"), "error.download.unavailable"),
    (("unsupported url", "is not a valid url"), "error.download.unsupported"),
    # "more expected"：下載到一半斷線（IncompleteRead）
    (("getaddrinfo", "timed out", "connection", "network is unreachable", "temporary failure", "more expected"),
     "error.download.network"),
)


def as_user_error(exc):
    """換成看得懂的 UserError；認不出來的回傳 None，照原樣回報。"""
    if isinstance(exc, UserError):
        return exc
    if isinstance(exc, OSError) and exc.errno == errno.ENOSPC:
        return UserError("error.disk_full")
    # 用類別名稱判斷，不必為此載入 yt-dlp
    if type(exc).__name__ in ("DownloadError", "ExtractorError"):
        text = str(exc).lower()
        for needles, key in _DOWNLOAD_HINTS:
            if any(needle in text for needle in needles):
                return UserError(key)
        return UserError("error.download.other")
    return None


def _existing_parent(path):
    path = os.path.abspath(path)
    while not os.path.exists(path) and os.path.dirname(path) != path:
        path = os.path.dirname(path)
    return path


def require_free_space(*folders, need_gb=MIN_FREE_GB):
    """任何一個要寫入的位置空間不夠就在開始前擋下，免得處理到一半才失敗。"""
    for folder in folders:
        if not folder:
            continue
        try:
            free = shutil.disk_usage(_existing_parent(folder)).free
        except OSError:
            continue  # 查不到就讓工作照常進行
        if free < need_gb * 1024**3:
            raise UserError("error.disk_low", drive=os.path.splitdrive(os.path.abspath(folder))[0] or folder,
                            free=f"{free / 1024**3:.1f}", need=need_gb)

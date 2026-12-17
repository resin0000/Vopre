"""檢查 GitHub Releases 有沒有新版本。只讀版本號，不下載也不執行任何東西。"""
import json
import os
import re
import urllib.request

REPO = "resin0000/EasyCover"
DOWNLOAD_PAGE = f"https://github.com/{REPO}/releases/latest"  # 寫死，不用回應裡的網址
_API = f"https://api.github.com/repos/{REPO}/releases/latest"


def _parse(tag):
    match = re.fullmatch(r"v?(\d+)\.(\d+)\.(\d+)", tag.strip())
    return tuple(map(int, match.groups())) if match else None


def check_for_update(current):
    """有較新的正式版本就回傳版本號，否則（含任何錯誤）回傳 None。"""
    try:
        request = urllib.request.Request(
            os.environ.get("EASYCOVER_UPDATE_API", _API),  # 環境變數僅供測試
            headers={"User-Agent": "EasyCover", "Accept": "application/vnd.github+json"},
        )
        with urllib.request.urlopen(request, timeout=5) as response:
            latest = _parse(json.load(response)["tag_name"])
        if latest and latest > _parse(current):
            return ".".join(map(str, latest))
    except Exception:
        pass
    return None

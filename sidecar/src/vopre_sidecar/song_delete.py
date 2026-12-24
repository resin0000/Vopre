"""
刪除一首歌：輸出資料夾裡 Vopre 產生的成品，加上這首歌的快取。

使用者自己放進輸出資料夾的檔案（例如 DAW 的錄音）不會動，這時資料夾和標記檔也會留著。
有檔案被其他程式開著（Windows 會鎖檔）時整個放棄並還原，不會只刪一半的成品。
"""
import os
import shutil

from .i18n import tr
from .song_cache import SongPaths, load_marker, load_meta, set_corrected_bpm

_STAGING = ".vopre-deleting"


class SongDeleteError(Exception):
    """不能刪除；訊息可以直接給使用者看。"""


def delete_song(song_name, song_dir):
    """刪除成品與快取，回傳因為不是 Vopre 產生而保留的檔名。"""
    song_dir = os.path.abspath(song_dir)
    paths = SongPaths(song_name, base_dir=os.path.dirname(song_dir))
    _check_is_this_song(paths, song_dir)

    staging, moved = os.path.join(song_dir, _STAGING), []
    try:
        for path in paths.output_files():
            if os.path.exists(path):
                os.makedirs(staging, exist_ok=True)
                target = os.path.join(staging, os.path.basename(path))
                os.replace(path, target)
                moved.append((path, target))
        if os.path.isdir(paths.cache_dir):
            shutil.rmtree(paths.cache_dir)
    except OSError as exc:
        for original, target in moved:
            os.replace(target, original)
        _remove_if_empty(staging)
        raise SongDeleteError(tr("error.delete_in_use", path=exc.filename or song_dir)) from exc

    shutil.rmtree(staging, ignore_errors=True)
    return _finish_song_dir(paths)


def can_delete(paths):
    """delete_song 會不會接受這首歌（給 App 決定要不要顯示刪除按鈕）。"""
    return _is_this_song(paths, os.path.abspath(paths.song_dir))


def _check_is_this_song(paths, song_dir):
    if not _is_this_song(paths, song_dir):
        raise SongDeleteError(tr("error.delete_not_vopre", path=song_dir))


def _is_this_song(paths, song_dir):
    """名稱必須是單純的資料夾名稱；輸出資料夾存在時必須有這首歌的標記檔。"""
    name = paths.song_name
    ok = name not in ("", ".", "..") and os.path.basename(name) == name and os.path.basename(song_dir) == name
    if ok and os.path.isdir(song_dir):
        marker, cached_id = load_marker(paths), load_meta(paths).get("source_id")
        ok = marker is not None and cached_id in (None, marker.get("source_id"))
    return ok


def _finish_song_dir(paths):
    """只剩標記檔就整個移除；還有別的檔案就留著（標記檔也留，之後重做才認得這個資料夾，但不留改過的速度）。"""
    if not os.path.isdir(paths.song_dir):
        return []
    ours = (os.path.basename(paths.marker_path), _STAGING)
    kept = sorted(name for name in os.listdir(paths.song_dir) if name not in ours)
    if not kept:
        shutil.rmtree(paths.song_dir, ignore_errors=True)
        return kept
    marker = load_marker(paths)
    if marker is not None:
        set_corrected_bpm(paths, marker.get("source_id"), None)
    return kept


def _remove_if_empty(folder):
    try:
        os.rmdir(folder)
    except OSError:
        pass

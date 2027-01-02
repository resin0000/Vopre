"""
刪除一首歌：輸出資料夾裡 Vopre 產生的成品，加上這首歌的快取。
成品只看標記檔；快取只有屬於這首歌時才刪（同名的另一首歌可能正在用，見 song_cache.owns_cache）。

使用者自己放進輸出資料夾的檔案（例如 DAW 的錄音）不會動，這時資料夾和標記檔也會留著。
有檔案被其他程式開著（Windows 會鎖檔）時整個放棄並還原，不會只刪一半的成品。
"""
import os
import shutil
import sys

from .file_locks import retry_locked
from .i18n import tr
from .song_cache import (
    DELETING,
    SongPaths,
    is_gone,
    is_plain_name,
    is_valid_marker,
    load_marker,
    owns_cache,
    update_marker,
)


class SongDeleteError(Exception):
    """不能刪除；訊息可以直接給使用者看。"""


def delete_song(song_name, song_dir):
    """刪除成品與快取，回傳因為不是 Vopre 產生而保留的檔名。"""
    song_dir = os.path.abspath(song_dir)
    paths = SongPaths(song_name, base_dir=os.path.dirname(song_dir))
    _check_is_this_song(paths, song_dir)
    with_cache = owns_cache(paths)

    staging, moved = os.path.join(song_dir, DELETING), []
    try:
        for path in paths.output_files():
            if os.path.exists(path):
                os.makedirs(staging, exist_ok=True)
                target = os.path.join(staging, os.path.basename(path))
                retry_locked(os.replace, path, target)
                moved.append((path, target))
        if with_cache:
            _delete_cache(paths)
    except OSError as exc:
        for original, target in moved:
            try:
                retry_locked(os.replace, target, original)
            except OSError as failed:  # 其他的還是要還原
                print(f"[sidecar] could not put back {original}: {failed}", file=sys.stderr, flush=True)
        _remove_if_empty(staging)
        raise SongDeleteError(tr("error.delete_in_use", path=exc.filename or song_dir)) from exc

    shutil.rmtree(staging, ignore_errors=True)
    return _finish_song_dir(paths)


def can_delete(paths):
    """delete_song 會不會接受這首歌（給 App 決定要不要顯示刪除按鈕）。"""
    return _is_this_song(paths, os.path.abspath(paths.song_dir))


def _delete_cache(paths):
    """先整個改名再刪：有檔案開著時改名就會失敗，不會刪到一半。"""
    doomed = paths.cache_dir + DELETING
    shutil.rmtree(doomed, ignore_errors=True)  # 上次沒刪乾淨的
    retry_locked(os.replace, paths.cache_dir, doomed)
    shutil.rmtree(doomed, ignore_errors=True)


def _check_is_this_song(paths, song_dir):
    if is_gone(paths):
        raise SongDeleteError(tr("error.song_folder_gone", path=os.path.dirname(song_dir)))
    if not _is_this_song(paths, song_dir):
        raise SongDeleteError(tr("error.delete_not_vopre", path=song_dir))


def _is_this_song(paths, song_dir):
    """
    名稱必須是單純的資料夾名稱。輸出資料夾存在時必須有讀得懂的標記檔；
    已經被使用者刪掉時，快取必須是它的。上一層不在（硬碟沒接）時不能確定，不算。
    """
    name = paths.song_name
    if not is_plain_name(name) or os.path.basename(song_dir) != name or is_gone(paths):
        return False
    return is_valid_marker(load_marker(paths)) if os.path.isdir(song_dir) else owns_cache(paths)


def _finish_song_dir(paths):
    """只剩標記檔就整個移除；還有別的檔案就留著（標記檔也留，之後重做才認得這個資料夾，但不留說明成品的欄位）。"""
    if not os.path.isdir(paths.song_dir):
        return []
    ours = (os.path.basename(paths.marker_path), os.path.basename(paths.new_marker_path), DELETING)
    kept = sorted(name for name in os.listdir(paths.song_dir) if name not in ours)
    if not kept:
        shutil.rmtree(paths.song_dir, ignore_errors=True)
        return kept
    marker = load_marker(paths)
    if marker is not None:
        update_marker(
            paths, marker.get("source_id"),
            bpm=None, lead_in_sec=None, midi_lead_in_sec=None, key=None, backing_voices=None,
            duet=None, duet_lead_in_sec=None,
        )
    return kept


def _remove_if_empty(folder):
    try:
        os.rmdir(folder)
    except OSError:
        pass

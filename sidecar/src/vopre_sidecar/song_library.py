"""
使用者的歌曲清單：還有快取的歌，加上快取已清掉、但資料夾裡還有成品的歌。

成品可能在任何一個輸出資料夾裡。預設的一定會找；其他的記在資料夾的 song_folders.json：
    {"folders": [絕對路徑, …], "filled": true}
每個工作會加上它寫入的那個；filled 表示以前的 meta.json 記的都補完了，還有無法確定的就是 false，之後再補。
預設資料夾不記，這樣整個資料夾搬走或複製後，不會連舊位置一起帶過去。

一首歌是（歌名, 資料夾）。快取只用歌名找，屬於誰見 song_cache.owns_cache。
"""

import os
import sys
import threading
from contextlib import contextmanager
from dataclasses import dataclass, field

from . import song_cache
from .config import APP_HOME
from .song_cache import (
    DELETING,
    MMO_FORMATS,
    SongPaths,
    cached_song_paths,
    can_redo,
    folder_key,
    has_unmoved_cache,
    is_gone,
    is_oldest_layout,
    is_other_songs_dir,
    is_valid_marker,
    list_cached_songs,
    load_marker,
    load_meta,
    owns_cache,
    read_json,
    same_folder,
    same_source,
    write_json,
)

SONG_FOLDERS_FILE = os.path.join(APP_HOME, "song_folders.json")
_folders_lock = threading.Lock()


# ---------------------------------------------------------------------------
# 有工作在跑時，不搬動也不補寫使用者的檔案
# ---------------------------------------------------------------------------
_tidy_lock = threading.Lock()
_working = threading.Event()


@contextmanager
def working():
    """處理或刪除歌曲期間：列清單仍然可以，但不會整理資料夾。正在整理時先等它做完。"""
    with _tidy_lock:
        _working.set()
    try:
        yield
    finally:
        _working.clear()


# ---------------------------------------------------------------------------
# song_folders.json
# ---------------------------------------------------------------------------
def _read_folders():
    data = read_json(SONG_FOLDERS_FILE)
    folders = data.get("folders")
    folders = [f for f in folders if isinstance(f, str) and f] if isinstance(folders, list) else []
    return folders, data.get("filled") is True


def song_folders():
    """預設資料夾以外要找的輸出資料夾，包括現在不在的。"""
    try:
        return _read_folders()[0]
    except OSError as exc:
        _warn(SONG_FOLDERS_FILE, exc)
        return []


def add_song_folders(new, filled=False):
    """加進要找的資料夾。寫不進去不影響工作；檔案打不開時不動它，免得蓋掉原來記的。"""
    with _folders_lock:
        try:
            folders, was_filled = _read_folders()
            known = {folder_key(f) for f in (*folders, song_cache.BASE_OUTPUT_DIR)}
            added = []
            for folder in map(os.path.abspath, new):
                if folder_key(folder) not in known:
                    known.add(folder_key(folder))
                    added.append(folder)
            if added or (filled and not was_filled):
                write_json(SONG_FOLDERS_FILE, {"folders": folders + added, "filled": filled or was_filled}, indent=2)
        except OSError as exc:
            _warn(SONG_FOLDERS_FILE, exc)


def remember_song_folder(paths):
    """工作要寫進這個資料夾：之後清掉快取也找得到。"""
    add_song_folders([os.path.dirname(os.path.abspath(paths.song_dir))])


def _fill_from_caches():
    """
    從快取記的輸出位置補上，全部都確定之後就不再做。歌曲資料夾還在的，要真的有那首歌的標記檔才收。
    不在的（例如硬碟沒接）也先收：等硬碟接回來時，快取可能已經清掉了。收錯也沒關係，找歌時還會看標記檔。
    """
    try:
        if _read_folders()[1]:
            return
    except OSError:
        return
    found, complete = [], True
    for name in song_cache.subfolders(song_cache.SONG_CACHE_DIR):
        if name.endswith(DELETING):
            continue
        try:
            paths = cached_song_paths(name)
            parent = os.path.dirname(os.path.abspath(paths.song_dir))
            marker = load_marker(paths)
            if is_valid_marker(marker):
                wanted = same_source(marker["source_id"], load_meta(paths).get("source_id"))
            else:
                wanted = marker is None and not os.path.isdir(paths.song_dir)
                if wanted and is_gone(paths) and _is_named_like_default(parent):
                    # 可能是這個資料夾複製來源的 songs，不在時 is_other_songs_dir 看不出來：等它回來再說
                    complete = False
                    continue
            if wanted and not is_other_songs_dir(parent):
                found.append(parent)
        except OSError as exc:
            _warn(name, exc)
            complete = False
    add_song_folders(found, filled=complete)


def _is_named_like_default(folder):
    default = os.path.basename(song_cache.BASE_OUTPUT_DIR)
    return os.path.normcase(os.path.basename(folder)) == os.path.normcase(default)


# ---------------------------------------------------------------------------
# 清單
# ---------------------------------------------------------------------------
@dataclass
class SavedSong:
    paths: SongPaths
    source_id: str | None
    owns_cache: bool  # 快取是不是這首歌的；不是的話沒有原曲、也沒有原始分軌
    finished: dict = field(default_factory=dict)  # {成品路徑: 修改時間}

    @property
    def name(self):
        return self.paths.song_name

    @property
    def dir(self):
        return self.paths.song_dir

    def has(self, *files):
        return any(f in self.finished for f in files)

    @property
    def modified(self):
        """最新的成品；沒有成品時是快取的時間。"""
        if self.finished:
            return max(self.finished.values())
        for folder in (self.paths.cache_dir, self.dir):
            try:
                return os.path.getmtime(folder)
            except OSError:
                continue
        return 0.0

    def describe(self):
        """songs.list 的一項。"""
        p = self.paths
        return {
            "name": self.name,
            "dir": self.dir,
            "modified": int(self.modified),
            "has_stems": self.has(p.out_inst, p.out_main, p.out_backing),
            "has_midi": self.has(p.main_mid, p.backing_mid),
            "has_lyrics": self.has(p.lyrics_txt),
            "has_mmo": self.has(*(p.mmo(ext) for ext in MMO_FORMATS)),
            "can_redo": can_redo(p),
        }


def _finished_files(paths):
    """資料夾裡還在的成品與修改時間。"""
    try:
        with os.scandir(paths.song_dir) as entries:
            found = {os.path.normcase(e.name): e.stat().st_mtime for e in entries if e.is_file()}
    except OSError:
        return {}
    names = {path: os.path.normcase(os.path.basename(path)) for path in paths.output_files()}
    return {path: found[name] for path, name in names.items() if name in found}


def _cached_song(name):
    """有快取（或舊版配置）的歌；快取不屬於它記的那個資料夾時回傳 None。"""
    paths = cached_song_paths(name)
    owned = owns_cache(paths)
    if not owned and not is_oldest_layout(paths) and not has_unmoved_cache(paths):
        return None
    marker = {} if is_gone(paths) else load_marker(paths) or {}
    source_id = load_meta(paths).get("source_id") if owned else None
    if source_id is None:
        source_id = marker.get("source_id")
    if source_id is None and not owned:  # 舊版的快取還在歌曲資料夾裡
        source_id = read_json(os.path.join(paths.legacy_cache_dir, "meta.json")).get("source_id")
    return SavedSong(paths, source_id, owned, _finished_files(paths))


def _song_in(folder, name):
    """資料夾裡有標記檔、又至少有一個成品的歌；其他的回傳 None。"""
    paths = SongPaths(name, base_dir=folder)
    marker = load_marker(paths)
    if marker is None:
        return None
    finished = _finished_files(paths)
    return SavedSong(paths, marker.get("source_id"), False, finished) if finished else None


def _one_per_source(songs):
    """
    同名、同來源、在兩個資料夾裡的是同一首歌，只留一個：快取記的那個資料夾還在就是它，否則是成品最新的。
    不知道來源的無法確定是不是同一首，都留著。
    """
    groups = {}
    for song in songs:
        key = (os.path.normcase(song.name), song.source_id if song.source_id is not None else folder_key(song.dir))
        groups.setdefault(key, []).append(song)
    for group in groups.values():
        home = next((s for s in group if s.owns_cache and os.path.isdir(s.dir)), None)
        yield home or max(group, key=lambda s: (bool(s.finished), s.modified))


def saved_songs(tidy=True):
    """
    所有的歌（新到舊）。tidy：沒有工作在跑時，順便整理舊版的配置（見 list_cached_songs）。
    """
    names = None
    if tidy:
        with _tidy_lock:
            if not _working.is_set():
                names = list_cached_songs()  # 先補標記檔，_fill_from_caches 才認得
                _fill_from_caches()
    if names is None:
        names = list_cached_songs(tidy=False)

    songs = {}

    def add(find, *args):
        try:
            song = find(*args)
        except OSError as exc:  # 一個資料夾讀不到，不影響其他的歌
            _warn(os.path.join(*args), exc)
            return
        if song is not None:
            songs.setdefault(folder_key(song.dir), song)

    for name in names:
        add(_cached_song, name)
    for folder in (song_cache.BASE_OUTPUT_DIR, *song_folders()):
        for name in song_cache.subfolders(folder):
            add(_song_in, folder, name)
    return sorted(_one_per_source(songs.values()), key=lambda s: s.modified, reverse=True)


def find_song(name, song_dir=None, tidy=True):
    """
    清單裡的（歌名, 資料夾）；不在清單裡時回傳 None，所以路徑不可能指到別的地方。
    沒給資料夾時選有快取的那首，再來是最新的。
    """
    named = [s for s in saved_songs(tidy) if s.name == name]
    if song_dir is not None:
        return next((s for s in named if same_folder(s.dir, song_dir)), None)
    return next((s for s in named if s.owns_cache), named[0] if named else None)


def _warn(what, exc):
    print(f"[sidecar] song list: {what}: {exc}", file=sys.stderr, flush=True)

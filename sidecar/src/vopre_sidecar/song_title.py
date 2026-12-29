"""
YouTube 影片標題 -> 歌名（資料夾名稱）。
只清看得出來的部分；分不出哪邊是歌名時寧可留著整段，不亂猜。
已經做過的歌一律沿用原本的名字，才找得到之前的快取。
"""
import os
import re

# 括號裡有這些字的整段丟掉
_NOISE = re.compile(
    r"official|music\s*video|lyric|audio|\bm/?v\b|\bpv\b|full\s*(ver|size)|\bhd\b|\b4k\b|"
    r"官方|完整版|高音質|高画質|歌詞|字幕|オリジナル|歌ってみた|cover",
    re.IGNORECASE,
)
# 不在括號裡、接在歌名後面的宣傳字樣
_TRAILING = re.compile(
    r"(\s*[-–—:：]?\s*(official(\s+(music\s+video|video|audio|mv|lyric\s+video))?|music\s+video|lyric\s+video|"
    r"\bm/?v\b|官方\s*(mv|完整版|音樂影片)?))+\s*$",
    re.IGNORECASE,
)
_CREDIT = re.compile(r"\s+(feat\.|ft\.|covered\s+by|cover(ed)?\s*[:：/／])\s*.*$", re.IGNORECASE)
_QUOTES = (r"《([^》]+)》", r"「([^」]+)」", r"『([^』]+)』")
# 引號前面是這些字時，引號裡是作品名，不是歌名
_WORK = re.compile(r"(アニメ|映画|ドラマ|ゲーム|動畫|电视剧|電視劇|電影)\s*$")


def _key(text):
    text = re.sub(r"\s*-\s*topic$|official|channel|公式|官方", "", str(text or ""), flags=re.IGNORECASE)
    return re.sub(r"\W+", "", text).casefold()


def _quoted(title):
    for pattern in _QUOTES:
        found = [m.group(1).strip() for m in re.finditer(pattern, title) if not _WORK.search(title[: m.start()])]
        if len(found) == 1 and found[0]:
            return found[0]
    return None


def _other_than_artist(title, info):
    """「A - B」只有一邊和歌手／頻道名稱相同時，取另一邊。"""
    parts = re.split(r"\s+[-–—]\s+", title)
    if len(parts) != 2:
        return title
    artists = {_key(info.get(field)) for field in ("artist", "uploader", "channel")} - {""}
    is_artist = [_key(part) in artists for part in parts]
    if is_artist.count(True) != 1:
        return title
    return parts[is_artist.index(False)]


def clean_title(info):
    """info 是 yt-dlp 的影片資訊。回傳歌名；什麼都清不出來時回傳原標題。"""
    original = str(info.get("title") or "").strip()
    track = str(info.get("track") or "").strip()
    if track:
        return track

    title = re.sub(r"【[^】]*】", " ", original)
    title = re.sub(
        r"[(（\[［]([^()（）\[\]［］]*)[)）\]］]",
        lambda m: " " if _NOISE.search(m.group(1)) else m.group(0),
        title,
    )
    name = _quoted(title)
    if name is None:
        # 「歌名 / 歌手」「歌名 | 頻道」：取第一段有內容的
        for part in re.split(r"[/／|｜]", _TRAILING.sub("", title)):
            part = _CREDIT.sub("", _TRAILING.sub("", part)).strip()
            if part:
                name = _other_than_artist(part, info)
                break
    name = re.sub(r"\s+", " ", name or "").strip(" -–—_:：")
    return name or original


def _saved_name(raw_name, source_id):
    """這個來源以前用過的名字；沒做過時回傳 None。"""
    from .song_cache import SongPaths, cache_source_id, load_meta
    from .song_library import saved_songs  # song_library 會用到 audio_sep，在這裡載入避免循環

    songs = saved_songs(tidy=False)
    for song in songs:
        if song.source_id == source_id:
            return song.name
    # 舊版沒記來源的快取是用原標題命名的
    cache = SongPaths(raw_name)
    if os.path.isdir(cache.cache_dir) and cache_source_id(raw_name, load_meta(cache)) is None:
        return raw_name
    return None


def pick_name(info, raw_name, source_id, simplify, sanitize):
    """raw_name 是原標題整理成的檔名。"""
    saved = _saved_name(raw_name, source_id)
    if saved is not None:
        return saved
    return sanitize(clean_title(info)) if simplify else raw_name

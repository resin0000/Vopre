"""
完成畫面與已處理歌曲的試聽音軌：告訴 App 可以播哪些檔、各從時間軸的哪裡開始。

所有音軌共用成品的時間軸（第一小節對齊格線），所以 App 切換音軌時可以停在同一秒。
成品本身已補好前置空白；沒補空白的檔（原曲）用 lead_in_sec 說明要晚幾秒開始。
"""
import io
import os
import sys

import mido
import soundfile as sf

from .beat_grid import fmt_bpm
from .file_locks import wait_unlocked
from .music_key import parse_key
from .song_cache import MMO_FORMATS, load_marker, load_meta, marked_lead_in

# 對唱分軌的 kind，順序同 song_cache.DUET_FILENAMES
_DUET_KINDS = {
    "male_female": ("male_lead", "male_harmony", "female_lead", "female_harmony"),
    "singers": ("singer1_lead", "singer1_harmony", "singer2_lead", "singer2_harmony"),
}


def save_original(source_wav, paths):
    """
    把原曲存進快取，讓完成畫面可以和分離結果對照。只用來聽，16-bit FLAC 就夠（比 24-bit 省空間）。
    存不進去只是少一軌試聽，不讓整個工作失敗。
    """
    try:
        os.makedirs(paths.cache_dir, exist_ok=True)
        wait_unlocked(paths.original)
        data, sr = sf.read(source_wav, dtype="float32", always_2d=True)
        sf.write(paths.original, data, sr, format="FLAC", subtype="PCM_16")
    except Exception as exc:  # noqa: BLE001 - 試聽副本不是必要的
        print(f"[sidecar] could not keep the original for preview: {exc}", file=sys.stderr, flush=True)
        try:
            os.remove(paths.original)
        except OSError:
            pass


def _tracks(*candidates):
    """[(kind, path, lead_in_sec)] → 給 App 的清單，略過不存在的檔。"""
    return [
        {"kind": kind, "path": path, "lead_in_sec": lead_in}
        for kind, path, lead_in in candidates
        if os.path.exists(path)
    ]


def stem_tracks(paths, pad_sec=0.0):
    """三軌分離：原曲 + 三個成品分軌（有對唱分軌再加上）。pad_sec 是成品補的前置空白。"""
    return _tracks(
        ("original", paths.original, pad_sec),
        ("instrumental", paths.out_inst, 0.0),
        ("main_vocal", paths.out_main, 0.0),
        ("backing_vocal", paths.out_backing, 0.0),
    ) + _duet_tracks(paths, pad_sec)


def _duet_tracks(paths, pad_sec):
    """時間軸和三軌對得上的對唱分軌；標記檔沒記、或補的空白不同（之後重做過）就不列。"""
    marker = load_marker(paths) or {}
    mode = marker.get("duet")
    if mode not in _DUET_KINDS or marker.get("duet_lead_in_sec") != pad_sec:
        return []
    return _tracks(*((kind, path, 0.0) for kind, path in zip(_DUET_KINDS[mode], paths.duet_outputs(mode))))


def mmo_tracks(paths, mmo_path):
    """MMO：原曲 + 混好的 MMO + 快取裡的和聲（MMO 不補前置空白，三者時間軸相同）。"""
    return _tracks(
        ("original", paths.original, 0.0),
        ("mmo", mmo_path, 0.0),
        ("backing_vocal", paths.raw_backing, 0.0),
    )


# ---------------------------------------------------------------------------
# 已處理的歌曲：只看資料夾裡還在的檔案
# ---------------------------------------------------------------------------
def saved_tracks(paths, owns_cache, lead_in):
    """
    以前處理過的歌還能播的音軌；成品都不在了就是空的（只剩原曲不算）。
    owns_cache：快取是這首歌的，才能播裡面的原曲與和聲。
    lead_in：成品分軌補的空白；None = 不知道，這時沒補空白的檔（原曲、MMO）對不齊分軌，不列出來。
    """
    mmo_path = _newest([paths.mmo(ext) for ext in MMO_FORMATS])
    if _has_stems(paths):
        tracks = stem_tracks(paths, lead_in or 0.0) + (_tracks(("mmo", mmo_path, lead_in)) if mmo_path else [])
        unknown = {"original", "mmo"} if lead_in is None else set() if owns_cache else {"original"}
        return [t for t in tracks if t["kind"] not in unknown]
    if mmo_path is None:
        return []
    return [t for t in mmo_tracks(paths, mmo_path) if owns_cache or t["kind"] == "mmo"]


def saved_lead_in(paths, owns_cache):
    """成品分軌前面補了幾秒空白；不知道時是 None。"""
    marked = marked_lead_in(paths)
    if marked is not None:
        return marked
    return _lead_in_of_stems(paths) if owns_cache else None


def saved_key(paths, owns_cache):
    """歌的調性（KeyInfo）；不知道時是 None。"""
    key = parse_key((load_marker(paths) or {}).get("key"))
    return parse_key(load_meta(paths).get("key")) if key is None and owns_cache else key


def _has_stems(paths):
    return any(os.path.exists(p) for p in (paths.out_inst, paths.out_main, paths.out_backing))


def parse_midi(data):
    """
    MIDI 檔內容的 (速度, 有沒有音符)，速度取兩位小數；讀不懂時是 None。
    只收內容、不自己開檔：mido 對壞掉的內容也丟 OSError，和檔案打不開分不出來。
    """
    try:
        messages = [m for track in mido.MidiFile(file=io.BytesIO(data), charset="utf8").tracks for m in track]
        tempo = next(m.tempo for m in messages if m.type == "set_tempo")
        return round(mido.tempo2bpm(tempo), 2), any(m.type == "note_on" and m.velocity > 0 for m in messages)
    except Exception:  # noqa: BLE001 - 壞掉的檔案什麼錯都可能有
        return None


def saved_bpm(paths):
    """目前成品的速度，讀自最後寫出的 MIDI；沒有 MIDI 或讀不懂時是空字串。"""
    path = _newest([paths.main_mid, paths.backing_mid])
    if path is None:
        return ""
    try:
        with open(path, "rb") as f:
            parsed = parse_midi(f.read())
        if parsed is None:
            raise ValueError("not a MIDI file with a tempo")
        return fmt_bpm(parsed[0])
    except Exception as exc:  # noqa: BLE001 - 壞掉的 MIDI 只是不顯示速度
        print(f"[sidecar] could not read the tempo of {path}: {exc!r}", file=sys.stderr, flush=True)
        return ""


def _newest(files):
    """最後修改的那個檔；都不存在時回傳 None。"""
    return max((p for p in files if os.path.exists(p)), key=os.path.getmtime, default=None)


def _lead_in_of_stems(paths):
    """
    成品比原始分軌長出來的秒數，就是當初補的前置空白；沒有一軌能比時回傳 None。
    不用 meta 的 bar_padding_sec：只做分軌時不會更新它，留著的是更早一次的值。
    """
    for raw, out in ((paths.raw_inst, paths.out_inst), (paths.raw_main, paths.out_main), (paths.raw_backing, paths.out_backing)):
        try:
            return max(0.0, round(sf.info(out).duration - sf.info(raw).duration, 6))
        except Exception:  # noqa: BLE001 - 少了其中一個檔就看下一軌
            continue
    return None

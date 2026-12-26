"""songs.info: what the app shows for a processed song, read from the files that are there."""

import json
import os
import threading

import numpy as np
import pretty_midi
import pytest
import soundfile as sf

from vopre_sidecar import api, rpc, song_cache
from vopre_sidecar.midi_transcribe import _write_midi
from vopre_sidecar.song_delete import SongDeleteError, delete_song

SR = 8000


def _wav(path, seconds=1.0):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    sf.write(path, np.zeros((int(SR * seconds), 2), dtype="float32"), SR)


def _midi(path, bpm, modified=1_000_000):
    _write_midi([pretty_midi.Instrument(0, name="Main_Vocal")], path, bpm)
    os.utime(path, (modified, modified))


@pytest.fixture
def call(tmp_path, monkeypatch):
    (tmp_path / "songs").mkdir()
    monkeypatch.setattr(song_cache, "BASE_OUTPUT_DIR", str(tmp_path / "songs"))
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(tmp_path / "cache"))
    sent = []
    conn = type("Conn", (), {"send": staticmethod(sent.append), "notify": lambda *_args: None})()
    server = rpc.Server(conn)
    api.register(server)

    def call(method, **params):
        server._run(server.methods[method], rpc.Request(1, method, params, threading.Event(), conn))
        return sent[-1]

    return call


@pytest.fixture
def info(call):
    return lambda: call("songs.info", name="Song")["result"]


@pytest.fixture
def song(call):
    """Cached stems of 1 s and their original; the song folder holds only the marker."""
    paths = song_cache.SongPaths("Song")
    meta = {"source_id": "src-1", "bar_padding_sec": 9.0}
    song_cache.remember_output_dir(paths, meta)
    song_cache.save_meta(paths, meta)
    for target in (paths.raw_inst_target, paths.raw_main_target, paths.raw_backing_target, paths.original):
        _wav(target)
    return paths


def _stems(paths, seconds):
    for path in (paths.out_inst, paths.out_main, paths.out_backing):
        _wav(path, seconds)


def _listed(result):
    return [(t["kind"], t["lead_in_sec"]) for t in result["preview"]]


def test_stems_with_a_lead_in(song, info):
    _stems(song, 1.5)
    _midi(song.main_mid, 140)
    result = info()
    assert _listed(result) == [("original", 0.5), ("instrumental", 0.0), ("main_vocal", 0.0), ("backing_vocal", 0.0)]
    assert (result["dir"], result["bpm"], result["can_delete"]) == (song.song_dir, "140", True)


def test_stems_only_after_midi_has_no_lead_in(song, info):
    _stems(song, 1.0)  # the meta still has the padding of the MIDI run
    assert _listed(info())[0] == ("original", 0.0)


@pytest.mark.parametrize("gone", ["out_inst", "out_main", "out_backing"])
def test_one_stem_missing(song, info, gone):
    _stems(song, 1.5)
    os.remove(getattr(song, gone))
    listed = _listed(info())
    assert listed[0] == ("original", 0.5)
    assert len(listed) == 3


def test_an_unreadable_stem_does_not_decide_the_lead_in(song, info):
    _stems(song, 1.5)
    with open(song.out_inst, "wb") as f:
        f.write(b"x")
    assert _listed(info())[0] == ("original", 0.5)


def test_stems_and_mmo_together(song, info):
    _stems(song, 1.5)
    _wav(song.mmo("wav"))
    listed = _listed(info())
    assert [kind for kind, _ in listed] == ["original", "instrumental", "main_vocal", "backing_vocal", "mmo"]
    assert listed[-1] == ("mmo", 0.5), "MMO files are not padded"


def test_mmo_only_lists_the_newest_format(song, info):
    _wav(song.mmo("wav"))
    _wav(song.mmo("flac"))
    os.utime(song.mmo("wav"), (1_000_000, 1_000_000))
    result = info()
    assert _listed(result) == [("original", 0.0), ("mmo", 0.0), ("backing_vocal", 0.0)]
    assert result["preview"][1]["path"] == song.mmo("flac")
    assert result["bpm"] == ""


def test_nothing_left_in_the_folder(song, info):
    assert info() == {
        "dir": song.song_dir,
        "bpm": "",
        "can_delete": True,
        "can_redo": True,
        "has_midi": False,
        "has_main_midi": False,
        "has_backing_midi": False,
        "preview": [],
    }


@pytest.mark.parametrize("name", ["Other", "../Song", "", None, 5, ["Song"]])
def test_unknown_names_are_refused(song, call, name):
    assert call("songs.info", name=name)["error"]["code"] == rpc.INVALID_PARAMS


def test_the_newest_midi_decides_the_tempo(song, info):
    _midi(song.main_mid, 140, 1_000_000)
    _midi(song.backing_mid, 74.96, 2_000_000)
    assert info()["bpm"] == "74.96"
    os.utime(song.main_mid, (3_000_000, 3_000_000))
    assert info()["bpm"] == "140"


@pytest.mark.parametrize("bpm", [20, 37.5, 281.56, 399.99, 400])
def test_the_tempo_reads_back_as_written(song, info, bpm):
    _midi(song.main_mid, bpm)
    assert float(info()["bpm"]) == bpm


@pytest.mark.parametrize("content", [b"", b"not midi", b"MThd\x00\x00\x00\x06\x00\x01\x00\x01\x00\xdc"])
def test_a_broken_midi_file_has_no_tempo(song, info, content):
    with open(song.main_mid, "wb") as f:
        f.write(content)
    assert info()["bpm"] == ""


def test_asking_changes_no_file(song, info, tmp_path):
    _stems(song, 1.5)
    song_cache.touch_last_used(song)

    def snapshot():
        return {str(p): p.stat().st_mtime_ns for p in tmp_path.rglob("*")}

    before = snapshot()
    info()
    assert snapshot() == before


# --- songs from old versions --------------------------------------------------


def _names(reply):
    return [(song["name"], song["dir"]) for song in reply["result"]["songs"]]


def _assert_delete_agrees(result):
    try:
        delete_song("Song", result["dir"])
        deleted = True
    except SongDeleteError:
        deleted = False
    assert deleted is result["can_delete"]


def test_oldest_layout_with_stems_in_the_song_folder(call, info):
    paths = song_cache.SongPaths("Song")
    _stems(paths, 1.0)
    result = info()
    assert _listed(result) == [("instrumental", 0.0), ("main_vocal", 0.0), ("backing_vocal", 0.0)]
    assert (result["can_delete"], result["can_redo"]) == (False, True)
    assert not os.path.exists(paths.marker_path)
    assert _names(call("songs.list")) == [("Song", paths.song_dir)]
    _assert_delete_agrees(result)


def test_cache_in_the_song_folder_without_an_output_dir(call, info):
    paths = song_cache.SongPaths("Song")
    _stems(paths, 1.5)
    for name in song_cache.STEM_FILENAMES:
        _wav(os.path.join(paths.legacy_cache_dir, "stems", name))
    with open(os.path.join(paths.legacy_cache_dir, "meta.json"), "w", encoding="utf-8") as f:
        json.dump({"source_id": "src-1", "bar_padding_sec": 0.5}, f)
    result = info()
    assert [kind for kind, _ in _listed(result)] == ["instrumental", "main_vocal", "backing_vocal"]
    assert result["can_delete"] is False
    assert _names(call("songs.list")) == [("Song", paths.song_dir)]
    _assert_delete_agrees(result)


@pytest.mark.parametrize("change", ["none", "folder gone", "no marker", "another song", "broken marker"])
def test_can_delete_agrees_with_delete(song, info, change):
    if change == "folder gone":
        os.remove(song.marker_path)
        os.rmdir(song.song_dir)
    elif change == "no marker":
        meta = song_cache.load_meta(song)
        del meta["bar_padding_sec"]  # otherwise listing the songs writes the marker again
        song_cache.save_meta(song, meta)
        os.remove(song.marker_path)
    elif change == "another song":
        song_cache.mark_song_dir(song, "src-2")
        _midi(song.main_mid, 90)
    elif change == "broken marker":
        with open(song.marker_path, "w", encoding="utf-8") as f:
            f.write("{")
    result = info()
    assert result["can_delete"] is (change in ("none", "folder gone", "another song"))
    _assert_delete_agrees(result)

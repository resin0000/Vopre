"""The tracks the done screen can play, and the copy of the original kept for it."""

import numpy as np
import soundfile as sf

from vopre_sidecar import preview, song_cache


def _paths(tmp_path, monkeypatch):
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(tmp_path / "cache"))
    paths = song_cache.SongPaths("Song", base_dir=str(tmp_path / "out"))
    (tmp_path / "out" / "Song").mkdir(parents=True)
    return paths


def _touch(*files):
    for path in files:
        with open(path, "wb") as f:
            f.write(b"x")


def test_original_is_kept_as_flac(tmp_path, monkeypatch):
    paths = _paths(tmp_path, monkeypatch)
    source = tmp_path / "source.wav"
    sf.write(source, np.zeros((4410, 2)), 44100, subtype="PCM_24")
    preview.save_original(str(source), paths)
    info = sf.info(paths.original)
    assert (info.format, info.subtype, info.frames) == ("FLAC", "PCM_16", 4410)


def test_unreadable_original_does_not_fail_the_job(tmp_path, monkeypatch):
    paths = _paths(tmp_path, monkeypatch)
    preview.save_original(str(tmp_path / "missing.wav"), paths)
    assert preview.stem_tracks(paths) == []


def test_only_the_original_waits_for_the_lead_in(tmp_path, monkeypatch):
    paths = _paths(tmp_path, monkeypatch)
    (tmp_path / "cache" / "Song").mkdir(parents=True)
    _touch(paths.original, paths.out_inst, paths.out_main, paths.out_backing)
    tracks = preview.stem_tracks(paths, 1.5)
    assert [(t["kind"], t["lead_in_sec"]) for t in tracks] == [
        ("original", 1.5),
        ("instrumental", 0.0),
        ("main_vocal", 0.0),
        ("backing_vocal", 0.0),
    ]


def test_songs_cached_before_this_feature_have_no_original(tmp_path, monkeypatch):
    paths = _paths(tmp_path, monkeypatch)
    _touch(paths.mmo("wav"))
    assert [t["kind"] for t in preview.mmo_tracks(paths, paths.mmo("wav"))] == ["mmo"]

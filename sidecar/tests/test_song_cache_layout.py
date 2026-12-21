"""Song caches live in the data folder (cache/songs), never in the output folder."""
import json
import os

import pytest

from vopre_sidecar import song_cache


@pytest.fixture
def dirs(tmp_path, monkeypatch):
    songs = tmp_path / "songs"
    cache = tmp_path / "cache" / "songs"
    songs.mkdir()
    cache.mkdir(parents=True)
    monkeypatch.setattr(song_cache, "BASE_OUTPUT_DIR", str(songs))
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(cache))
    return songs, cache, tmp_path


def _fake_stems(paths):
    os.makedirs(paths.raw_stems_dir, exist_ok=True)
    for target in (paths.raw_inst_target, paths.raw_main_target, paths.raw_backing_target):
        with open(target, "wb") as f:
            f.write(b"x")


def test_cache_is_outside_the_output_folder(dirs):
    songs, cache, tmp = dirs
    custom = tmp / "elsewhere"
    paths = song_cache.SongPaths("Song", base_dir=str(custom))
    assert paths.song_dir == str(custom / "Song")
    assert paths.cache_dir == str(cache / "Song")
    assert not paths.cache_dir.startswith(paths.song_dir)


def test_same_source_reuses_the_cache_from_any_output_folder(dirs):
    songs, cache, tmp = dirs
    first = song_cache.resolve_song_paths("Song", "src-1")
    song_cache.save_meta(first, {"source_id": "src-1"})
    _fake_stems(first)

    again = song_cache.resolve_song_paths("Song", "src-1", base_dir=str(tmp / "custom"))
    assert again.song_name == "Song"
    assert again.has_raw_stems()

    other = song_cache.resolve_song_paths("Song", "src-2", base_dir=str(tmp / "custom"))
    assert other.song_name == "Song_2"


def test_legacy_output_cache_moves_into_the_data_folder(dirs):
    songs, cache, tmp = dirs
    out = tmp / "custom"
    legacy = out / "Song" / ".cache"
    (legacy / "stems").mkdir(parents=True)
    (legacy / "meta.json").write_text(json.dumps({"source_id": "src-1"}), encoding="utf-8")

    paths = song_cache.resolve_song_paths("Song", "src-1", base_dir=str(out))
    assert paths.song_name == "Song"
    assert not legacy.exists()
    assert song_cache.load_meta(paths)["source_id"] == "src-1"


def test_duplicate_legacy_cache_is_dropped_but_another_songs_is_kept(dirs):
    songs, cache, tmp = dirs
    paths = song_cache.SongPaths("Song", base_dir=str(tmp / "a"))
    song_cache.save_meta(paths, {"source_id": "src-1"})

    same = tmp / "a" / "Song" / ".cache"
    same.mkdir(parents=True)
    (same / "meta.json").write_text(json.dumps({"source_id": "src-1"}), encoding="utf-8")
    song_cache.migrate_output_cache(paths)
    assert not same.exists()

    other_paths = song_cache.SongPaths("Song", base_dir=str(tmp / "b"))
    other = tmp / "b" / "Song" / ".cache"
    other.mkdir(parents=True)
    (other / "meta.json").write_text(json.dumps({"source_id": "src-9"}), encoding="utf-8")
    song_cache.migrate_output_cache(other_paths)
    assert other.exists()


def test_cached_song_goes_back_to_its_last_output_folder(dirs):
    songs, cache, tmp = dirs
    out = tmp / "custom"
    out.mkdir()
    paths = song_cache.SongPaths("Song", base_dir=str(out))
    meta = {"source_id": "src-1"}
    song_cache.remember_output_dir(paths, meta)
    song_cache.save_meta(paths, meta)
    _fake_stems(paths)

    assert song_cache.cached_song_paths("Song").song_dir == str(out / "Song")
    assert song_cache.list_cached_songs() == ["Song"]

    # The remembered folder is gone (e.g. an unplugged drive): fall back to the default one.
    os.rmdir(out)
    assert song_cache.cached_song_paths("Song").song_dir == str(songs / "Song")

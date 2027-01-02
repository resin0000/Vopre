"""Song caches live in the data folder (cache/songs), never in the output folder."""
import json
import os
import shutil

import numpy as np
import pytest
import soundfile as sf

from vopre_sidecar import beat_grid, song_cache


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

    # The remembered folder is gone (e.g. an unplugged drive): not the default one, which may hold another song.
    shutil.rmtree(out)
    assert song_cache.cached_song_paths("Song").song_dir == str(out / "Song")


def _fake_output(paths):
    os.makedirs(paths.song_dir, exist_ok=True)
    for p in (paths.out_inst, paths.out_main, paths.out_backing):
        with open(p, "wb") as f:
            f.write(b"padded")


def test_padded_stems_are_not_taken_as_raw_after_clearing_the_cache(dirs):
    songs, cache, tmp = dirs
    paths = song_cache.resolve_song_paths("Song", "src-1")
    meta = {"source_id": "src-1", "bar_padding_sec": 1.2}
    song_cache.remember_output_dir(paths, meta)
    song_cache.save_meta(paths, meta)
    _fake_output(paths)

    shutil.rmtree(cache / "Song")  # Settings → clear cache

    assert song_cache.list_cached_songs() == []
    song_cache.migrate_legacy_layout(paths)
    assert not paths.has_raw_stems()
    # The same song comes back to its own folder.
    assert song_cache.resolve_song_paths("Song", "src-1").song_name == "Song"


def test_marker_is_backfilled_for_songs_made_before_it(dirs):
    songs, cache, tmp = dirs
    paths = song_cache.SongPaths("Song")
    song_cache.save_meta(paths, {"source_id": "src-1", "bar_padding_sec": 0.5, "output_dir": str(songs)})
    _fake_stems(paths)
    _fake_output(paths)
    assert not os.path.exists(paths.marker_path)

    assert song_cache.list_cached_songs() == ["Song"]
    assert os.path.exists(paths.marker_path)


def test_a_new_song_does_not_overwrite_an_existing_output_folder(dirs):
    songs, cache, tmp = dirs
    # Another song's folder whose cache was cleared.
    first = song_cache.resolve_song_paths("audio", "src-1")
    song_cache.remember_output_dir(first, {"source_id": "src-1"})
    _fake_output(first)
    assert song_cache.resolve_song_paths("audio", "src-2").song_name == "audio_2"

    # A folder Vopre did not make.
    (songs / "track").mkdir()
    (songs / "track" / "notes.txt").write_text("mine", encoding="utf-8")
    assert song_cache.resolve_song_paths("track", "src-3").song_name == "track_2"

    # An empty folder is free.
    (songs / "empty").mkdir()
    assert song_cache.resolve_song_paths("empty", "src-4").song_name == "empty"


def test_cache_hit_skips_an_output_folder_owned_by_another_song(dirs):
    songs, cache, tmp = dirs
    out = tmp / "custom"
    paths = song_cache.SongPaths("Song", base_dir=str(out))
    song_cache.save_meta(paths, {"source_id": "src-1"})
    song_cache.mark_song_dir(paths, "src-9")
    assert song_cache.resolve_song_paths("Song", "src-1", base_dir=str(out)).song_name == "Song_2"


def test_cache_hit_skips_non_vopre_folder_in_custom_output_dir(dirs):
    songs, cache, tmp = dirs
    first = song_cache.resolve_song_paths("Song", "src-1")
    meta = {"source_id": "src-1"}
    song_cache.remember_output_dir(first, meta)
    song_cache.save_meta(first, meta)

    out = tmp / "custom"
    foreign = out / "Song"
    foreign.mkdir(parents=True)
    (foreign / "notes.txt").write_text("mine", encoding="utf-8")

    resolved = song_cache.resolve_song_paths("Song", "src-1", base_dir=str(out))
    assert resolved.song_name == "Song_2"
    assert (foreign / "notes.txt").read_text(encoding="utf-8") == "mine"


def test_touch_last_used_marks_the_cache_and_updates_its_time(dirs):
    songs, cache, tmp = dirs
    paths = song_cache.SongPaths("Song")
    song_cache.touch_last_used(paths)
    marker = os.path.join(paths.cache_dir, song_cache.LAST_USED)
    assert os.path.exists(marker)
    os.utime(marker, (1_000_000, 1_000_000))
    song_cache.touch_last_used(paths)
    assert os.path.getmtime(marker) > 1_000_000


def test_cached_flac_is_written_out_as_wav(dirs):
    tmp = dirs[2]
    t = np.linspace(0, 0.2, 8820, dtype=np.float32)
    audio = np.column_stack([0.3 * np.sin(2 * np.pi * 440 * t), 0.2 * np.sin(2 * np.pi * 660 * t)])
    sf.write(tmp / "src.wav", audio, 44100, subtype="PCM_24")

    paths = song_cache.SongPaths("FlacSong")
    song_cache.save_cached_audio(str(tmp / "src.wav"), paths.raw_inst_target)
    assert paths.raw_inst.endswith(".flac")
    assert os.path.exists(paths.raw_inst)

    # A pad of 0 still converts to WAV instead of copying the FLAC bytes onto .wav
    for pad_sec, frames in ((0.0, 8820), (0.1, 8820 + 4410)):
        out = str(tmp / f"out_{pad_sec}.wav")
        beat_grid.write_padded_wav(paths.raw_inst, out, pad_sec)
        assert (sf.info(out).format, sf.info(out).frames) == ("WAV", frames)

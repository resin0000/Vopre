"""Deleting a song removes what Vopre made, and nothing else."""

import os
import shutil

import pytest

from vopre_sidecar import song_cache
from vopre_sidecar.song_delete import SongDeleteError, delete_song


@pytest.fixture
def song(tmp_path, monkeypatch):
    """A processed song with every output Vopre can write, and its cache."""
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(tmp_path / "cache"))
    paths = song_cache.SongPaths("Song", base_dir=str(tmp_path / "out"))
    meta = {"source_id": "src-1"}
    song_cache.remember_output_dir(paths, meta)
    song_cache.save_meta(paths, meta)
    for path in paths.output_files():
        with open(path, "wb") as f:
            f.write(b"x")
    return paths


def test_removes_outputs_and_cache(song):
    assert delete_song("Song", song.song_dir) == []
    assert not os.path.exists(song.song_dir)
    assert not os.path.exists(song.cache_dir)


def test_files_the_user_added_stay(song):
    mine = os.path.join(song.song_dir, "my take.wav")
    with open(mine, "wb") as f:
        f.write(b"x")
    assert delete_song("Song", song.song_dir) == ["my take.wav"]
    assert sorted(os.listdir(song.song_dir)) == [".vopre.json", "my take.wav"]
    # Still this song's folder, so processing it again doesn't become "Song_2"
    assert song_cache.resolve_song_paths("Song", "src-1", base_dir=song.base_dir).song_name == "Song"


def test_output_folder_already_gone(song):
    shutil.rmtree(song.song_dir)
    assert delete_song("Song", song.song_dir) == []
    assert not os.path.exists(song.cache_dir)


def test_a_folder_elsewhere_does_not_take_the_cache(song, tmp_path):
    (tmp_path / "elsewhere").mkdir()
    for parent in ("elsewhere", "unplugged"):
        with pytest.raises(SongDeleteError):
            delete_song("Song", str(tmp_path / parent / "Song"))
    assert os.path.exists(song.cache_dir) and os.path.exists(song.out_inst)


def test_the_cache_of_another_song_with_this_name_stays(song):
    song_cache.mark_song_dir(song, "src-2")
    assert delete_song("Song", song.song_dir) == []
    assert not os.path.exists(song.song_dir)
    assert song_cache.load_meta(song)["source_id"] == "src-1"


@pytest.mark.parametrize("change", ["no marker", "broken marker"])
def test_refuses_folders_that_are_not_known_to_be_this_songs(song, change):
    os.remove(song.marker_path)
    if change == "broken marker":
        with open(song.marker_path, "w", encoding="utf-8") as f:
            f.write("{")
    with pytest.raises(SongDeleteError):
        delete_song("Song", song.song_dir)
    assert os.path.exists(song.out_inst) and os.path.exists(song.cache_dir)


@pytest.mark.parametrize("name", ["", "..", "../Song", "Other"])
def test_refuses_names_that_do_not_match_the_folder(song, name):
    with pytest.raises(SongDeleteError):
        delete_song(name, song.song_dir)
    assert os.path.exists(song.cache_dir)


def test_a_locked_file_leaves_everything_in_place(song, monkeypatch):
    real = os.replace

    def replace(src, dst):
        if src == song.out_backing:
            raise PermissionError(13, "in use", src)
        real(src, dst)

    monkeypatch.setattr(os, "replace", replace)
    with pytest.raises(SongDeleteError, match="03_Backing_Vocal"):
        delete_song("Song", song.song_dir)
    assert all(os.path.exists(p) for p in song.output_files())
    assert os.path.exists(song.cache_dir)
    assert not os.path.exists(os.path.join(song.song_dir, ".vopre-deleting"))

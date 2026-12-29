"""The songs the app lists, and that what it does to one of them touches no other song.

Everything goes through the methods the app calls. The pipeline is the real one without the models:
the source file's content is its identity, its name is the title."""

import json
import os
import shutil
import threading
from pathlib import Path
from types import SimpleNamespace

import numpy as np
import pretty_midi
import pytest
import soundfile as sf

from vopre_sidecar import api, audio_sep, i18n, models, pipeline, rpc, song_cache, song_library
from vopre_sidecar.beat_grid import TempoGrid
from vopre_sidecar.i18n import tr
from vopre_sidecar.midi_transcribe import _write_midi

SR = 8000


def _wav(path, seconds=1.0):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    sf.write(path, np.zeros((int(SR * seconds), 2), dtype="float32"), SR)


def _write(path, text="x"):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def _marker(folder):
    return json.loads((Path(folder) / song_cache.SONG_MARKER).read_text(encoding="utf-8"))


def _snapshot(*folders):
    return {str(p): p.read_bytes() for folder in folders for p in Path(folder).rglob("*") if p.is_file()}


def _old_mtime(folder, when):
    for p in Path(folder).iterdir():
        os.utime(p, (when, when))


@pytest.fixture
def app(tmp_path, monkeypatch):
    songs, cache = tmp_path / "data" / "songs", tmp_path / "data" / "cache" / "songs"
    songs.mkdir(parents=True)
    cache.mkdir(parents=True)
    folders_file = tmp_path / "data" / "song_folders.json"
    monkeypatch.setattr(song_cache, "BASE_OUTPUT_DIR", str(songs))
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(cache))
    monkeypatch.setattr(song_library, "SONG_FOLDERS_FILE", str(folders_file))
    monkeypatch.setattr(models, "missing", lambda _ids: [])
    before = i18n.language()
    i18n.set_language("en")

    sent, progress = [], []
    state = SimpleNamespace(
        tmp=tmp_path, songs=songs, cache=cache, folders_file=folders_file, progress=progress, cancel_at=None, on=None
    )
    cancel = threading.Event()

    def notify(_method, params):
        progress.append(params)
        if state.on is not None:
            state.on(params)
        if params["stage"] == state.cancel_at:
            cancel.set()

    conn = SimpleNamespace(send=sent.append, notify=notify)
    server = rpc.Server(conn)
    api.register(server)

    def call(method, **params):
        spec = server.methods[method]
        if spec.exclusive:
            assert server._exclusive.acquire(blocking=False)  # _run releases it
        cancel.clear()
        server._run(spec, rpc.Request(1, method, params, cancel, conn))
        return sent[-1]

    def probe(_url, file, **_):
        return audio_sep.sanitize_filename(Path(file).stem), "file:" + Path(file).read_text(encoding="utf-8")

    def separate(_source_wav, _temp_dir, paths, progress=None, **_kwargs):
        progress(0.1, "sep_karaoke", None)
        for target in (paths.raw_inst_target, paths.raw_main_target, paths.raw_backing_target):
            _wav(target)

    def main_midi(_audio, mid, midi_tempo, **_kwargs):
        _write_midi([pretty_midi.Instrument(0, name="Main_Vocal")], mid, midi_tempo)
        return [], None

    def backing_midi(_audio, mid, midi_tempo, **_kwargs):
        _write_midi([pretty_midi.Instrument(0, name="Backing")], mid, midi_tempo)
        return 2

    monkeypatch.setattr(pipeline, "probe_source", probe)
    monkeypatch.setattr(pipeline, "prepare_source_wav", lambda *_args: str(tmp_path / "source.wav"))
    monkeypatch.setattr(pipeline, "separate_three_stems", separate)
    monkeypatch.setattr(pipeline, "detect_tempo_grid", lambda *_args, **_kwargs: TempoGrid(120.0, 0.5))
    monkeypatch.setattr(
        pipeline, "analyze_harmonic_chroma_with_blocks", lambda _p: ([5, 1, 4, 1, 5, 4, 1, 5, 1, 4, 1, 4], [])
    )
    monkeypatch.setattr(pipeline, "transcribe_main_vocal", main_midi)
    monkeypatch.setattr(pipeline, "transcribe_backing_vocal", backing_midi)
    _wav(str(tmp_path / "source.wav"))

    def job(source, cancel_at=None, **params):
        progress.clear()
        state.cancel_at = cancel_at
        return call("job.run", source=source, dereverb=None, use_gpu=False, **params)

    def separate_song(name, source, **params):
        """A new job for a file called `name`; `source` is its content. Returns the reply."""
        file = tmp_path / "files" / source / f"{name}.wav"
        _write(file, source)
        if "output_dir" in params:
            params["output_dir"] = str(params["output_dir"])
        return job({"file": str(file)}, **params)

    def listed(**only):
        found = call("songs.list")["result"]["songs"]
        return [s for s in found if all(s[key] == value for key, value in only.items())]

    def pairs():
        return sorted((s["name"], str(Path(s["dir"]).parent)) for s in listed())

    def info(name, folder=None):
        params = {} if folder is None else {"dir": str(folder)}
        return call("songs.info", name=name, **params)

    def trim(name):
        shutil.rmtree(cache / name)

    state.call, state.job, state.separate, state.listed = call, job, separate_song, listed
    state.pairs, state.info, state.trim = pairs, info, trim
    yield state
    i18n.set_language(before)


NO_MIDI = {"run_main_midi": False, "run_backing_midi": False}


@pytest.fixture
def twins(app):
    """One name, two sources: "a" lost its cache and is elsewhere, "b" owns the cache."""
    elsewhere = app.tmp / "elsewhere"
    app.separate("Song", "a", output_dir=elsewhere)
    app.trim("Song")
    # Before this version a second "Song" could take the name; now it takes writing the files by hand.
    meta = {"source_id": "file:b", "sep_quality": "x", "bar_padding_sec": 1.5}
    b = song_cache.SongPaths("Song")
    for target in (b.raw_inst_target, b.raw_main_target, b.raw_backing_target, b.original):
        _wav(target)
    song_cache.remember_output_dir(b, meta)
    song_cache.save_meta(b, meta)
    for out in (b.out_inst, b.out_main, b.out_backing):
        _wav(out, 2.5)
    app.a, app.b = elsewhere / "Song", Path(b.song_dir)
    return app


# --- which songs are listed ---------------------------------------------------


def test_cached_and_trimmed_songs(app):
    app.separate("One", "1")
    app.separate("Two", "2", output_dir=app.tmp / "custom")
    app.separate("Three", "3")
    app.trim("Two")
    app.trim("Three")
    assert app.pairs() == [
        ("One", str(app.songs)),
        ("Three", str(app.songs)),
        ("Two", str(app.tmp / "custom")),
    ]
    assert [s["name"] for s in app.listed(can_redo=True)] == ["One"]


def test_what_the_list_says_about_a_song(app):
    result = app.separate(
        "Song", "a", lyric={"enabled": True, "language": "ja", "reference_lyrics": "la"}, run_main_midi=False
    )["result"]
    (song,) = app.listed()
    assert abs(song.pop("modified") - os.path.getmtime(result["stems"]["instrumental"])) < 60
    assert song == {
        "name": "Song",
        "dir": result["song_dir"],
        "has_stems": True,
        "has_midi": True,
        "has_lyrics": True,
        "has_mmo": False,
        "can_redo": True,
    }
    app.separate("Track", "b", mode="mmo")
    (track,) = app.listed(name="Track")
    assert [track[k] for k in ("has_stems", "has_midi", "has_lyrics", "has_mmo")] == [False, False, False, True]


def test_the_newest_finished_file_dates_a_song(app):
    app.separate("Old", "1")
    app.separate("New", "2")
    _old_mtime(app.songs / "Old", 1_000_000)
    _old_mtime(app.songs / "New", 1_000_000)
    os.utime(app.songs / "New" / "04_Main_Vocal.mid", (2_000_000, 2_000_000))
    assert [(s["name"], s["modified"]) for s in app.listed()] == [("New", 2_000_000), ("Old", 1_000_000)]

    # Without finished files the cache's time counts
    for p in (app.songs / "Old").glob("0*"):
        p.unlink()
    os.utime(app.cache / "Old", (3_000_000, 3_000_000))
    assert app.listed(name="Old")[0]["modified"] == 3_000_000


def test_a_marker_without_finished_files_is_no_song(app):
    app.separate("Song", "a")
    app.trim("Song")
    for p in (app.songs / "Song").glob("0*"):
        p.unlink()
    _write(app.songs / "Song" / "my take.wav")
    assert app.listed() == []


def test_a_folder_elsewhere_that_comes_and_goes(app):
    usb = app.tmp / "usb"
    app.separate("Song", "a", output_dir=usb)
    app.separate("Kept", "b", output_dir=usb)
    app.trim("Song")
    before = app.listed()
    usb.rename(app.tmp / "unplugged")

    # The cached one stays with the folder it remembers; the other can't be seen
    (kept,) = app.listed()
    assert (kept["name"], Path(kept["dir"]), kept["can_redo"]) == ("Kept", usb / "Kept", False)
    result = app.info("Kept")["result"]
    assert (result["can_redo"], result["can_delete"], result["preview"]) == (False, False, [])
    reply = app.call("songs.delete", name="Kept", dir=kept["dir"])
    assert tr("error.song_folder_gone", path=str(usb)) == reply["error"]["message"]
    assert (app.cache / "Kept").is_dir()

    (app.tmp / "unplugged").rename(usb)
    assert app.listed() == before


def test_the_same_source_in_two_folders_is_one_song(app):
    other = app.tmp / "other"
    app.separate("Song", "a")
    app.separate("Song", "a", output_dir=other)
    assert app.pairs() == [("Song", str(other))], "where the cache says"
    app.separate("Song", "a")
    assert app.pairs() == [("Song", str(app.songs))]

    # Without the cache: the newest finished files
    app.trim("Song")
    _old_mtime(app.songs / "Song", 1_000_000)
    assert app.pairs() == [("Song", str(other))]
    _old_mtime(other / "Song", 500_000)
    assert app.pairs() == [("Song", str(app.songs))]
    assert (other / "Song" / "01_Instrumental.wav").exists()


def test_the_other_copy_is_listed_when_the_remembered_folder_was_deleted(app):
    other = app.tmp / "other"
    app.separate("Song", "a", output_dir=other)
    app.separate("Song", "a")
    shutil.rmtree(app.songs / "Song")
    (song,) = app.listed()
    assert (Path(song["dir"]), song["can_redo"]) == (other / "Song", False)


def test_copies_of_unknown_sources_are_not_merged(app):
    for folder in (app.songs, app.tmp / "other"):
        _write(folder / "Song" / "01_Instrumental.wav")
        _write(folder / "Song" / ".vopre.json", '{"source_id": null}')
    song_library.add_song_folders([str(app.tmp / "other")])
    assert len(app.pairs()) == 2


def _refuse(monkeypatch, module, name, refused, times=None):
    """`module.name` fails for the path `refused` as if another program had it open: always, or `times` times."""
    real, failed = getattr(module, name), []

    def call(path, *args):
        if str(path) == str(refused) and (times is None or len(failed) < times):
            failed.append(path)
            raise PermissionError(13, "in use", str(path))
        return real(path, *args)

    monkeypatch.setattr(module, name, call)


def _refuse_meta(app, monkeypatch):
    _refuse(monkeypatch, song_cache, "read_json", app.cache / "Song" / "meta.json")


def _refuse_folder(app, monkeypatch, times=None):
    _refuse(monkeypatch, song_cache.os, "listdir", app.songs / "Song", times)


def _refuse_folder_once(app, monkeypatch):
    _refuse_folder(app, monkeypatch, times=1)


@pytest.mark.parametrize("refuse", [_refuse_meta, _refuse_folder])
def test_a_song_that_cannot_be_read_does_not_empty_the_list(app, monkeypatch, capfd, refuse):
    app.separate("Song", "a")
    app.separate("Other", "b")
    refuse(app, monkeypatch)
    assert sorted((s["name"], s["can_redo"]) for s in app.listed()) == [("Other", True), ("Song", False)]
    assert "[sidecar] can't tell if" in capfd.readouterr().err
    assert app.info("Song")["result"]["can_redo"] is False


@pytest.mark.parametrize("mode", ["separate", "mmo"])
@pytest.mark.parametrize("refuse", [_refuse_meta, _refuse_folder, _refuse_folder_once])
def test_a_redo_of_a_song_that_cannot_be_read_says_why(app, monkeypatch, refuse, mode):
    app.separate("Song", "a")
    before = _snapshot(app.tmp / "data")
    refuse(app, monkeypatch)
    reply = app.job({"song": "Song", "dir": str(app.songs / "Song")}, mode=mode)
    assert "in use" in reply["error"]["message"]
    assert _snapshot(app.tmp / "data") == before


# --- songs from old versions --------------------------------------------------


def _oldest_layout(app, name="Song"):
    paths = song_cache.SongPaths(name)
    for out in (paths.out_inst, paths.out_main, paths.out_backing):
        _wav(out)
    return paths


def test_the_oldest_layout_can_be_redone_once_without_a_second_lead_in(app):
    paths = _oldest_layout(app)
    (song,) = app.listed()
    assert song["can_redo"] is True
    result = app.info("Song")["result"]
    assert (result["can_redo"], result["can_delete"]) == (True, False)
    assert "lead_in_sec" not in result

    result = app.job({"song": "Song", "dir": paths.song_dir})["result"]
    assert result["pad_sec"] == 1.5
    assert sf.info(paths.out_inst).duration == 2.5
    app.job({"song": "Song", "dir": paths.song_dir})
    assert sf.info(paths.out_inst).duration == 2.5


def test_the_oldest_layout_next_to_a_cache_of_its_name(app):
    """The cache belongs to a song elsewhere: the old folder is neither redone nor put into that cache."""
    app.separate("Song", "b", output_dir=app.tmp / "elsewhere")
    paths = _oldest_layout(app)
    before = _snapshot(app.songs, app.cache / "Song" / "stems")
    assert app.pairs() == [("Song", str(app.tmp / "elsewhere"))]
    reply = app.job({"song": "Song", "dir": paths.song_dir})
    assert reply["error"]["message"] == tr("error.song_stems_missing")
    assert _snapshot(app.songs, app.cache / "Song" / "stems") == before


def _cache_in_song_folder(app, **meta):
    paths = _oldest_layout(app)
    for name in song_cache.STEM_FILENAMES:
        _wav(os.path.join(paths.legacy_cache_dir, "stems", name))
    _write(os.path.join(paths.legacy_cache_dir, "meta.json"), json.dumps({"source_id": "file:a", **meta}))
    return paths


def test_old_layouts_wait_for_the_job_to_end(app):
    paths = _cache_in_song_folder(app)
    unmarked = song_cache.SongPaths("Unmarked")
    app.separate("Unmarked", "u")
    os.remove(unmarked.marker_path)
    before = _snapshot(app.songs)

    during = []

    def ask(_params):
        if not during:
            during.append((app.listed(), app.info("Song")["result"]["can_redo"], app.folders_file.exists()))

    app.on = ask
    app.separate("Other", "o")
    app.on = None
    names, can_redo, _filled = during[0]
    assert sorted((s["name"], s["can_redo"]) for s in names) == [("Song", True), ("Unmarked", True)]
    assert can_redo is True
    shutil.rmtree(app.songs / "Other")
    assert _snapshot(app.songs) == before, "nothing was moved or marked"
    assert os.path.isdir(paths.legacy_cache_dir)

    app.listed()
    assert not os.path.exists(paths.legacy_cache_dir)
    assert _marker(unmarked.song_dir) == {"source_id": "file:u"}
    assert (app.cache / "Song" / "stems").is_dir()


def test_a_job_waits_while_songs_are_tidied(app):
    started = threading.Event()

    def job():
        with song_library.working():
            started.set()

    with song_library._tidy_lock:
        thread = threading.Thread(target=job)
        thread.start()
        assert not started.wait(0.1)
    thread.join(5)
    assert started.is_set() and not song_library._working.is_set()


def test_a_song_marked_while_listing_is_not_taken_for_the_oldest_layout_after_a_trim(app):
    app.separate("Song", "a")
    paths = song_cache.SongPaths("Song")
    os.remove(paths.marker_path)
    app.listed()
    app.trim("Song")
    (song,) = app.listed()
    assert (song["can_redo"], sf.info(paths.out_inst).duration) == (False, 2.5)
    before = _snapshot(app.songs)
    reply = app.job({"song": "Song", "dir": song["dir"]})
    assert reply["error"]["message"] == tr("error.song_stems_missing")
    assert _snapshot(app.songs) == before


# --- song_folders.json --------------------------------------------------------


def _folders(app):
    return json.loads(app.folders_file.read_text(encoding="utf-8"))


def test_folders_of_earlier_jobs_are_filled_in_once(app):
    custom, unmarked, gone = app.tmp / "custom", app.tmp / "unmarked", app.tmp / "gone"
    app.separate("One", "1", output_dir=custom)
    app.separate("Two", "2", output_dir=unmarked)
    app.separate("Three", "3", output_dir=gone)
    app.separate("Four", "4")
    app.separate("Five", "5", output_dir=app.tmp / "deleted")
    # Another song's marker: that folder says nothing about this one
    _write(unmarked / "Two" / ".vopre.json", '{"source_id": "file:other"}')
    shutil.rmtree(gone)
    # What a deletion that was cut off leaves
    shutil.rmtree(app.tmp / "deleted")
    (app.cache / "Five").rename(app.cache / f"Five{song_cache.DELETING}")
    app.folders_file.unlink()
    app.listed()
    # The missing folder may be on a drive that isn't connected
    assert set(_folders(app)["folders"]) == {str(custom), str(gone)}
    assert _folders(app)["filled"] is True

    app.folders_file.write_text('{"folders": [], "filled": true}', encoding="utf-8")
    app.listed()
    assert _folders(app)["folders"] == []


@pytest.mark.parametrize("mount_point_stays", [False, True])
def test_a_song_on_an_unplugged_drive_is_listed_again_after_a_trim(app, mount_point_stays):
    usb, away = app.tmp / "usb", app.tmp / "away"
    app.separate("Song", "a", output_dir=usb)
    app.folders_file.unlink()
    usb.rename(away)
    if mount_point_stays:
        usb.mkdir()
    app.listed()
    app.trim("Song")
    assert app.listed() == []
    if mount_point_stays:
        usb.rmdir()
    away.rename(usb)
    assert app.pairs() == [("Song", str(usb))]


@pytest.mark.parametrize("of_another_vopre", [False, True])
def test_a_missing_folder_named_like_the_default_one_is_added_when_it_can_be_checked(app, of_another_vopre):
    """It may be the songs folder of the data folder that this one was copied from."""
    place, away, gone = app.tmp / "place", app.tmp / "away", app.tmp / "gone"
    app.separate("Song", "a", output_dir=place / "songs")
    app.separate("Other", "b", output_dir=gone)
    if of_another_vopre:
        (place / "cache" / "songs").mkdir(parents=True)
    app.folders_file.unlink()
    shutil.rmtree(gone)
    place.rename(away)
    for _ in range(2):
        app.listed()
        assert _folders(app) == {"folders": [str(gone)], "filled": False}

    away.rename(place)
    app.listed()
    added = [] if of_another_vopre else [str(place / "songs")]
    assert _folders(app) == {"folders": [str(gone), *added], "filled": True}


def test_a_marker_that_cannot_be_opened_is_looked_at_again(app, monkeypatch):
    one, two = app.tmp / "one", app.tmp / "two"
    app.separate("One", "1", output_dir=one)
    app.separate("Two", "2", output_dir=two)
    app.folders_file.unlink()
    with monkeypatch.context() as patch:
        _refuse(patch, song_cache, "read_json", one / "One" / ".vopre.json")
        app.listed()
    assert _folders(app) == {"folders": [str(two)], "filled": False}
    app.listed()
    assert _folders(app) == {"folders": [str(two), str(one)], "filled": True}


def test_a_job_before_the_first_list_does_not_stop_the_fill(app):
    app.separate("One", "1", output_dir=app.tmp / "a")
    app.folders_file.unlink()
    app.separate("Two", "2", output_dir=app.tmp / "b")
    assert _folders(app) == {"folders": [str(app.tmp / "b")], "filled": False}
    app.listed()
    assert _folders(app) == {"folders": [str(app.tmp / "b"), str(app.tmp / "a")], "filled": True}


@pytest.mark.parametrize("text", ["", "{", "[]", '{"folders": 5}', '{"folders": [null, 3]}'])
def test_a_broken_folders_file_counts_as_empty(app, text):
    app.separate("Song", "a", output_dir=app.tmp / "custom")
    app.folders_file.write_text(text, encoding="utf-8")
    assert app.pairs() == [("Song", str(app.tmp / "custom"))]
    app.separate("Next", "b", output_dir=app.tmp / "next")
    assert str(app.tmp / "next") in _folders(app)["folders"]


def test_a_folders_file_that_cannot_be_read_is_not_overwritten(app, monkeypatch):
    song_library.add_song_folders(["C:/one" if os.name == "nt" else "/one"])
    before = app.folders_file.read_bytes()

    def refuse(_path):
        raise PermissionError(13, "in use")

    monkeypatch.setattr(song_library, "read_json", refuse)
    song_library.add_song_folders([str(app.tmp)])
    assert app.folders_file.read_bytes() == before


def test_two_writers_at_once_lose_nothing(app):
    wanted = [str(app.tmp / f"folder {i}") for i in range(40)]
    halves = [threading.Thread(target=lambda part=part: [song_library.add_song_folders([f]) for f in part])
              for part in (wanted[::2], wanted[1::2])]  # fmt: skip
    for thread in halves:
        thread.start()
    for thread in halves:
        thread.join()
    assert sorted(_folders(app)["folders"]) == sorted(wanted)
    assert [p.name for p in app.folders_file.parent.iterdir() if p.is_file()] == ["song_folders.json"]


@pytest.mark.parametrize("old_place", ["still there", "gone"])
@pytest.mark.parametrize("folders_file", ["copied", "not yet made"])
def test_a_copied_data_folder_leaves_the_old_place_alone(app, monkeypatch, old_place, folders_file):
    app.separate("Song", "a")
    app.separate("Trimmed", "b")
    app.trim("Trimmed")
    app.listed()
    if folders_file == "not yet made":
        app.folders_file.unlink()
    old, new = app.tmp / "data", app.tmp / "copy"
    shutil.copytree(old, new)
    if old_place == "gone":
        shutil.rmtree(old)
    before = _snapshot(old)
    monkeypatch.setattr(song_cache, "BASE_OUTPUT_DIR", str(new / "songs"))
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(new / "cache" / "songs"))
    monkeypatch.setattr(song_library, "SONG_FOLDERS_FILE", str(new / "song_folders.json"))

    assert app.pairs() == [("Song", str(new / "songs")), ("Trimmed", str(new / "songs"))]
    assert app.listed(name="Song")[0]["can_redo"] is True
    result = app.job({"song": "Song"})["result"]
    assert Path(result["song_dir"]) == new / "songs" / "Song"
    assert app.call("songs.delete", name="Song", dir=result["song_dir"])["result"] == {"kept": []}
    assert _snapshot(old) == before


# --- one name, two sources ----------------------------------------------------


def test_each_of_two_songs_with_one_name_is_described_by_its_own_files(twins):
    assert twins.pairs() == sorted([("Song", str(twins.a.parent)), ("Song", str(twins.b.parent))])
    a, b = twins.info("Song", twins.a)["result"], twins.info("Song", twins.b)["result"]
    assert (a["can_redo"], a["can_delete"], Path(a["dir"])) == (False, True, twins.a)
    assert (b["can_redo"], b["can_delete"], Path(b["dir"])) == (True, True, twins.b)
    # "a" has no original: the one in the cache is the other song's
    assert [t["kind"] for t in a["preview"]] == ["instrumental", "main_vocal", "backing_vocal"]
    assert [t["kind"] for t in b["preview"]] == ["original", "instrumental", "main_vocal", "backing_vocal"]
    assert Path(twins.info("Song")["result"]["dir"]) == twins.b, "without a folder: the one with the cache"


@pytest.mark.parametrize("mode", ["separate", "mmo"])
def test_a_redo_writes_only_to_the_song_it_was_opened_for(twins, mode):
    before = _snapshot(twins.a, twins.b, twins.cache)
    reply = twins.job({"song": "Song", "dir": str(twins.a)}, mode=mode)
    assert reply["error"]["message"] == tr("error.song_stems_missing")
    assert _snapshot(twins.a, twins.b, twins.cache) == before

    a = _snapshot(twins.a)
    assert Path(twins.job({"song": "Song", "dir": str(twins.b)}, mode=mode)["result"]["song_dir"]) == twins.b
    assert _snapshot(twins.a) == a


def test_a_redo_does_not_go_to_the_folder_of_the_other_song(twins):
    before = _snapshot(twins.a, twins.b)
    reply = twins.job({"song": "Song", "dir": str(twins.b)}, output_dir=str(twins.a.parent))
    assert reply["error"]["message"] == tr("error.song_folder_taken", path=str(twins.a))
    assert _snapshot(twins.a, twins.b) == before


def test_deleting_one_of_two_songs_leaves_the_other(twins):
    b = _snapshot(twins.b, twins.cache)
    assert twins.call("songs.delete", name="Song", dir=str(twins.a))["result"] == {"kept": []}
    assert not twins.a.exists()
    assert _snapshot(twins.b, twins.cache) == b


def test_deleting_the_one_with_the_cache_leaves_the_other(twins):
    a = _snapshot(twins.a)
    assert twins.call("songs.delete", name="Song", dir=str(twins.b))["result"] == {"kept": []}
    assert not twins.b.exists() and not (twins.cache / "Song").exists()
    assert _snapshot(twins.a) == a
    assert twins.pairs() == [("Song", str(twins.a.parent))]


@pytest.mark.parametrize("with_dir", [True, False])
@pytest.mark.parametrize("mode", ["separate", "mmo"])
def test_an_unplugged_redo_writes_nothing_to_a_namesake_in_the_default_folder(app, with_dir, mode):
    usb = app.tmp / "usb"
    app.separate("Song", "a", output_dir=usb)
    _write(app.songs / "Song" / "01_Instrumental.wav", "another song")
    _write(app.songs / "Song" / ".vopre.json", '{"source_id": "file:z"}')
    shutil.rmtree(usb)
    before = _snapshot(app.tmp / "data")
    source = {"song": "Song", "dir": str(usb / "Song")} if with_dir else {"song": "Song"}
    reply = app.job(source, mode=mode)
    assert reply["error"]["message"] == tr("error.song_folder_gone", path=str(usb))
    assert set(reply["error"]["data"]["messages"]) == set(i18n.LANGUAGES)
    assert _snapshot(app.tmp / "data") == before
    assert not usb.exists()


def test_a_redo_refuses_a_folder_that_now_belongs_to_another_source(app):
    app.separate("Song", "a")
    _write(app.songs / "Song" / ".vopre.json", '{"source_id": "file:z"}')
    before = _snapshot(app.tmp / "data")
    reply = app.job({"song": "Song"})
    assert reply["error"]["message"] == tr("error.song_folder_taken", path=str(app.songs / "Song"))
    assert _snapshot(app.tmp / "data") == before


def test_a_new_song_never_gets_a_name_that_is_listed(app):
    app.separate("Song", "a", output_dir=app.tmp / "elsewhere")
    app.trim("Song")
    assert app.separate("Song", "b")["result"]["song"] == "Song_2"
    # The song that has the name keeps it, wherever it is written
    assert app.separate("Song", "a")["result"]["song"] == "Song"
    assert app.separate("Song", "b")["result"]["song"] == "Song_2"


def test_songs_that_already_share_a_name_keep_it(twins):
    result = twins.separate("Song", "b")["result"]
    assert (result["song"], Path(result["song_dir"])) == ("Song", twins.b)


def test_the_cache_of_an_unknown_source_is_not_given_to_another(app):
    """The meta has no source, but the marker in its folder does."""
    app.separate("Song", "a", output_dir=app.tmp / "elsewhere")
    meta_file = app.cache / "Song" / "meta.json"
    meta = json.loads(meta_file.read_text(encoding="utf-8"))
    del meta["source_id"]
    meta_file.write_text(json.dumps(meta), encoding="utf-8")
    assert app.separate("Song", "b")["result"]["song"] == "Song_2"


# --- owned as before ----------------------------------------------------------


def test_a_song_folder_the_user_deleted(app):
    app.separate("Song", "a", output_dir=app.tmp / "custom")
    folder = app.tmp / "custom" / "Song"
    shutil.rmtree(folder)
    (song,) = app.listed()
    assert (Path(song["dir"]), song["can_redo"]) == (folder, True)
    assert Path(app.job({"song": "Song", "dir": str(folder)})["result"]["song_dir"]) == folder
    assert (folder / "01_Instrumental.wav").exists()

    shutil.rmtree(folder)
    assert app.info("Song")["result"]["can_delete"] is True
    assert app.call("songs.delete", name="Song", dir=str(folder))["result"] == {"kept": []}
    assert app.listed() == [] and not (app.cache / "Song").exists()


def test_a_first_job_cancelled_after_the_separation(app):
    assert app.separate("Song", "a", cancel_at="sep_karaoke")["error"]["code"] == rpc.REQUEST_CANCELLED
    assert "output_dir" not in json.loads((app.cache / "Song" / "meta.json").read_text(encoding="utf-8"))
    (song,) = app.listed()
    assert (Path(song["dir"]), song["can_redo"], song["has_stems"]) == (app.songs / "Song", True, False)
    assert app.job({"song": "Song", "dir": song["dir"]})["result"]["reused_stems"] is True


def test_the_users_own_folder_with_the_name_of_an_unfinished_song(app):
    """The cache doesn't say where it belongs, and nothing in the folder looks like Vopre's."""
    app.separate("Song", "a", cancel_at="sep_karaoke")
    _write(app.songs / "Song" / "notes.txt", "mine")
    (song,) = app.listed()
    assert song["can_redo"] is False
    assert app.info("Song")["result"]["can_delete"] is False
    reply = app.job({"song": "Song", "dir": song["dir"]})
    assert reply["error"]["message"] == tr("error.song_folder_taken", path=song["dir"])
    assert [p.name for p in (app.songs / "Song").iterdir()] == ["notes.txt"]


def test_a_folder_without_its_marker_can_be_redone_but_not_deleted(app):
    app.separate("Song", "a")
    paths = song_cache.SongPaths("Song")
    meta = song_cache.load_meta(paths)
    del meta["bar_padding_sec"]  # otherwise listing the songs writes the marker again
    song_cache.save_meta(paths, meta)
    os.remove(paths.marker_path)
    result = app.info("Song")["result"]
    assert (result["can_redo"], result["can_delete"]) == (True, False)
    assert "error" in app.call("songs.delete", name="Song", dir=paths.song_dir)
    assert "result" in app.job({"song": "Song", "dir": paths.song_dir})


# --- only listed pairs --------------------------------------------------------


def test_pairs_that_are_not_listed_are_refused(app):
    app.separate("Song", "a")
    other = app.tmp / "other"
    _write(other / "Song" / ".vopre.json", '{"source_id": "file:a"}')
    _write(other / "Song" / "01_Instrumental.wav")
    app.listed()
    before = _snapshot(app.tmp / "data", other)
    for name, folder in [
        ("Song", other / "Song"),
        ("Song", app.songs),
        ("Other", app.songs / "Song"),
        ("../songs/Song", app.songs / "Song"),
    ]:
        assert app.info(name, folder)["error"]["code"] == rpc.INVALID_PARAMS
        assert app.call("songs.delete", name=name, dir=str(folder))["error"]["code"] == rpc.INVALID_PARAMS
    assert app.call("songs.info", name="Song", dir=5)["error"]["code"] == rpc.INVALID_PARAMS
    assert _snapshot(app.tmp / "data", other) == before


@pytest.mark.parametrize("language", list(i18n.LANGUAGES))
def test_a_song_that_is_gone_is_explained_in_the_users_language(app, capfd, language):
    app.separate("Song", "a")
    (song,) = app.listed()
    shutil.rmtree(song["dir"])
    app.trim("Song")
    i18n.set_language(language)
    expected = {"code": rpc.INVALID_PARAMS, "message": i18n.messages()["error.song_not_found"][i18n.LOCALES[language]]}
    capfd.readouterr()
    for method, params in [
        ("songs.info", {"name": "Song"}),
        ("songs.info", {"name": "Song", "dir": song["dir"]}),
        ("songs.delete", {"name": "Song", "dir": song["dir"]}),
    ]:
        assert app.call(method, **params)["error"] == expected
        logged = capfd.readouterr().err
        assert "'Song'" in logged and ("dir" not in params or repr(song["dir"]) in logged)


@pytest.mark.parametrize(
    "method, params",
    [
        ("songs.info", {}),
        ("songs.info", {"name": 5}),
        ("songs.info", {"name": "Song", "dir": 5}),
        ("songs.delete", {"name": "Song"}),
        ("songs.delete", {"name": "Song", "dir": 5}),
        ("songs.delete", {"name": 5, "dir": "x"}),
    ],
)
def test_names_and_folders_of_the_wrong_type_are_no_missing_song(app, method, params):
    """Only a bug sends those, so the text is not the one for the user."""
    error = app.call(method, **params)["error"]
    assert error["code"] == rpc.INVALID_PARAMS and error["message"] != tr("error.song_not_found")


@pytest.mark.parametrize(
    "source",
    [
        {"song": "Song", "dir": "elsewhere"},
        {"song": "Song", "dir": None},
        {"file": "x.wav", "dir": "x"},
        {"song": "Song", "file": "x.wav"},
        {"dir": "Song"},
        {"song": 5},
        {},
    ],
)
def test_bad_sources_are_refused(app, source):
    assert app.job(source)["error"]["code"] == rpc.INVALID_PARAMS


@pytest.mark.parametrize("name", ["", "..", "../Song", "a/b"])
def test_a_song_name_that_is_a_path_is_never_opened(app, name):
    assert "error" in app.job({"song": name})
    assert _snapshot(app.tmp / "data") == {}


# --- job.progress -------------------------------------------------------------


@pytest.mark.parametrize("mode", ["separate", "mmo"])
@pytest.mark.parametrize("redo", [False, True])
def test_progress_names_the_song_before_its_first_write(app, mode, redo):
    app.separate("Song", "a")
    app.trim("Song") if not redo else None
    folders = (app.songs, app.cache)
    before, when_named = _snapshot(*folders), []

    def look(params):
        if "song" in params and not when_named:
            when_named.append((params["song"], Path(params["song_dir"]), _snapshot(*folders) == before))

    app.on = look
    folder = app.songs / "Song"
    source = {"song": "Song", "dir": str(folder)} if redo else {"file": str(app.tmp / "files" / "a" / "Song.wav")}
    assert "result" in app.job(source, mode=mode)
    assert when_named == [("Song", folder, True)]
    first = next(i for i, p in enumerate(app.progress) if "song" in p)
    assert all(p["song"] == "Song" for p in app.progress[first:])
    assert first <= 1
    fractions = [p["fraction"] for p in app.progress]
    assert fractions == sorted(fractions)


# --- a result names the song as the list does ---------------------------------


def _same_file_in_any_case(folder):
    """Whether the file system takes "Song" and "SONG" for one name (usual on Windows and macOS)."""
    _write(folder / "case")
    return (folder / "CASE").exists()


def _assert_listed(app, result):
    """The result's pair is the only song, and is accepted wherever a song is asked for."""
    name, folder = result["song"], result["song_dir"]
    assert [(s["name"], s["dir"]) for s in app.listed()] == [(name, folder)]
    assert name in os.listdir(Path(folder).parent)
    assert app.info(name, folder)["result"]["can_delete"]
    redone = app.job({"song": name, "dir": folder})["result"]
    assert (redone["song"], redone["song_dir"]) == (name, folder)


@pytest.mark.parametrize("mode", ["separate", "mmo"])
@pytest.mark.parametrize("trimmed", [False, True])
@pytest.mark.parametrize("custom", [False, True])
def test_the_same_source_with_its_title_in_another_case(app, mode, trimmed, custom):
    if not _same_file_in_any_case(app.tmp):
        pytest.skip("Song and SONG are two folders here")
    where = {"output_dir": app.tmp / "custom"} if custom else {}
    app.separate("Song", "a", **where)
    if trimmed:
        app.trim("Song")
    result = app.separate("SONG", "a", mode=mode, **where)["result"]
    assert result["song"] == "Song"
    assert app.progress[-1]["song"] == "Song"
    _assert_listed(app, result)
    assert app.call("songs.delete", name=result["song"], dir=result["song_dir"])["result"] == {"kept": []}
    assert app.listed() == [] and os.listdir(app.cache) == []


def test_numbered_names_in_another_case(app):
    if not _same_file_in_any_case(app.tmp):
        pytest.skip("Song and SONG are two folders here")
    app.separate("Song", "a")
    app.separate("Song", "b")
    assert app.separate("SONG", "b")["result"]["song"] == "Song_2"
    assert app.separate("SONG", "a")["result"]["song"] == "Song"
    assert app.separate("SONG", "c")["result"]["song"] == "SONG_3"


def test_a_cache_and_a_folder_in_different_cases(app):
    """The list goes by the cache while there is one, then by the folder."""
    if not _same_file_in_any_case(app.tmp):
        pytest.skip("Song and SONG are two folders here")
    app.separate("Song", "a")
    os.rename(app.songs / "Song", app.songs / "SONG")
    result = app.separate("song", "a")["result"]
    assert result["song"] == "Song"
    assert app.info("Song", result["song_dir"])["result"]["can_redo"]
    app.trim("Song")
    result = app.separate("song", "a")["result"]
    assert result["song"] == "SONG"
    _assert_listed(app, result)


def test_titles_in_two_cases_are_two_songs_where_folders_are(app):
    if _same_file_in_any_case(app.tmp):
        pytest.skip("Song and SONG are one folder here")
    app.separate("Song", "a")
    assert app.separate("SONG", "a")["result"]["song"] == "SONG"
    assert sorted(s["name"] for s in app.listed()) == ["SONG", "Song"]


@pytest.mark.parametrize("title", ["Wait.", "Wait...", "Wait. ."])
def test_a_title_that_ends_in_dots(app, title):
    result = app.separate(title, "a")["result"]
    assert result["song"] == ("Wait" if os.name == "nt" else title)
    _assert_listed(app, result)


@pytest.mark.skipif(os.name != "nt", reason="only Windows drops the dots")
def test_a_song_from_when_windows_dropped_the_dots(app):
    app.separate("Wait", "a")  # what "Wait." became on disk
    result = app.separate("Wait.", "a")["result"]
    assert (result["song"], result["reused_stems"]) == ("Wait", True)
    assert app.separate("Wait.", "b")["result"]["song"] == "Wait_2"


# --- files that are open elsewhere --------------------------------------------


@pytest.mark.skipif(os.name != "nt", reason="only Windows locks open files")
def test_a_file_the_player_still_has_open(app):
    folder = app.songs / "Song"
    app.separate("Song", "a")
    held = open(folder / "03_Backing_Vocal.wav", "rb")
    # Python opens files without letting others delete them, as a player might
    timer = threading.Timer(0.5, held.close)
    timer.start()
    assert app.call("songs.delete", name="Song", dir=str(folder))["result"] == {"kept": []}
    timer.join()


def test_a_file_that_stays_locked_stops_the_job_before_any_stem_changes(app, monkeypatch):
    from vopre_sidecar import file_locks

    folder = app.songs / "Song"
    app.separate("Song", "a")
    before = _snapshot(folder)
    tries, real = [], file_locks._open_for_writing

    def locked(path):
        if path.endswith("03_Backing_Vocal.wav"):
            tries.append(path)
            raise PermissionError(13, "in use", path)
        real(path)

    monkeypatch.setattr(file_locks, "_open_for_writing", locked)
    monkeypatch.setattr(file_locks, "LOCK_WAIT_SEC", 0.2)
    reply = app.job({"song": "Song"}, midi={"manual_bpm": 90})
    assert reply["error"]["message"] == tr("error.file_in_use", path=str(folder / "03_Backing_Vocal.wav"))
    assert len(tries) > 1
    assert _snapshot(folder) == before

    # It lets go in time
    left = [1, 2]

    def for_a_moment(path):
        if left:
            left.pop()
            raise PermissionError(13, "in use", path)

    monkeypatch.setattr(file_locks, "_open_for_writing", for_a_moment)
    assert "result" in app.job({"song": "Song"})


# --- the marker ---------------------------------------------------------------


def _set(folder, **fields):
    _write(Path(folder) / ".vopre.json", json.dumps({**_marker(folder), **fields}))


def test_what_a_job_writes_into_the_marker(app):
    app.separate("Song", "a")
    marker = _marker(app.songs / "Song")
    assert marker == {
        "source_id": "file:a", "lead_in_sec": 1.5, "midi_lead_in_sec": 1.5, "key": "C major", "backing_voices": 2,
    }  # fmt: skip


def test_every_field_survives_later_jobs(app):
    folder = app.songs / "Song"
    app.separate("Song", "a")
    _set(folder, bpm=60.0, key="F# minor", backing_voices=3, later={"x": 1})

    app.job({"song": "Song"}, mode="mmo")
    assert _marker(folder) == {
        "source_id": "file:a", "bpm": 60.0, "lead_in_sec": 1.5, "midi_lead_in_sec": 1.5, "key": "F# minor",
        "backing_voices": 3, "later": {"x": 1},
    }  # fmt: skip
    app.job({"song": "Song"}, **NO_MIDI)
    marker = _marker(folder)
    assert marker.pop("lead_in_sec") == 0.0, "the stems are written without one now"
    assert marker == {
        "source_id": "file:a", "bpm": 60.0, "midi_lead_in_sec": 1.5, "key": "F# minor", "backing_voices": 3,
        "later": {"x": 1},
    }  # fmt: skip
    app.job({"song": "Song"}, run_backing_midi=False)
    assert _marker(folder) == {
        "source_id": "file:a", "bpm": 60.0, "lead_in_sec": 3.5, "midi_lead_in_sec": 3.5, "key": "C major",
        "backing_voices": 3, "later": {"x": 1},
    }  # fmt: skip


def test_the_lead_in_stays_behind_when_the_song_moves(app):
    folder, other = app.songs / "Song", app.tmp / "other"
    app.separate("Song", "a")
    _set(folder, bpm=60.0)
    app.job({"song": "Song"}, mode="mmo", output_dir=str(other))
    assert _marker(other / "Song") == {"source_id": "file:a", "bpm": 60.0, "key": "C major", "backing_voices": 2}
    assert _marker(folder)["lead_in_sec"] == 1.5

    # A folder that knows its own lead-in keeps it
    _set(other / "Song", lead_in_sec=0.25, mine=True)
    app.job({"song": "Song", "dir": str(other / "Song")}, mode="mmo", output_dir=str(app.songs))
    app.job({"song": "Song"}, mode="mmo", output_dir=str(other))
    marker = _marker(other / "Song")
    assert (marker["lead_in_sec"], marker["mine"]) == (0.25, True)


def test_an_interrupted_write_leaves_the_old_marker(app, monkeypatch, capfd):
    app.separate("Song", "a")
    paths = song_cache.SongPaths("Song")
    before = _marker(paths.song_dir)

    def interrupted(*_args, **_kwargs):
        raise KeyboardInterrupt

    with monkeypatch.context() as patch:
        patch.setattr(song_cache.os, "fsync", interrupted)
        with pytest.raises(KeyboardInterrupt):
            song_cache.update_marker(paths, "file:a", bpm=70.0)
    assert _marker(paths.song_dir) == before
    assert not os.path.exists(paths.new_marker_path)

    # The process died before it could clean up: the rest of the write is not the user's file
    _write(paths.new_marker_path, "{")
    assert app.call("songs.delete", name="Song", dir=paths.song_dir)["result"] == {"kept": []}
    assert not os.path.exists(paths.song_dir)


def test_a_marker_that_cannot_be_read_is_not_overwritten(app, monkeypatch, capfd):
    app.separate("Song", "a")
    paths = song_cache.SongPaths("Song")
    before = _snapshot(app.songs)

    def refuse(_path):
        raise PermissionError(13, "in use")

    monkeypatch.setattr(song_cache, "read_json", refuse)
    song_cache.update_marker(paths, "file:a", bpm=70.0)
    assert _snapshot(app.songs) == before
    assert "could not write" in capfd.readouterr().err


def test_an_unknown_source_does_not_erase_a_known_one(app):
    app.separate("Song", "a")
    paths = song_cache.SongPaths("Song")
    song_cache.mark_song_dir(paths, None)
    assert _marker(paths.song_dir)["source_id"] == "file:a"


def test_after_a_delete_that_keeps_files(app):
    folder = app.songs / "Song"
    app.separate("Song", "a")
    _set(folder, bpm=60.0, later=1)
    _write(folder / "my take.wav")
    assert app.call("songs.delete", name="Song", dir=str(folder))["result"] == {"kept": ["my take.wav"]}
    assert _marker(folder) == {"source_id": "file:a", "later": 1}


# --- songs.info after a trim --------------------------------------------------


def test_a_trim_changes_only_the_original_and_the_redo(app):
    app.separate("Song", "a")
    app.job({"song": "Song"}, mode="mmo")
    before = app.info("Song")["result"]
    assert (before["lead_in_sec"], before["key"]["en"], before["backing_voices"]) == (1.5, "C Major", 2)
    assert set(before["key"]) == set(i18n.LANGUAGES)
    assert [t["kind"] for t in before["preview"]] == [
        "original", "instrumental", "main_vocal", "backing_vocal", "mmo",
    ]  # fmt: skip

    app.trim("Song")
    after = app.info("Song")["result"]
    assert after["preview"] == before["preview"][1:]
    assert after["preview"][-1]["lead_in_sec"] == 1.5
    assert (before.pop("can_redo"), after.pop("can_redo")) == (True, False)
    del before["preview"], after["preview"]
    assert after == before


def test_an_older_song_without_its_lead_in(app):
    app.separate("Song", "a")
    app.job({"song": "Song"}, mode="mmo")
    folder = app.songs / "Song"
    _write(folder / ".vopre.json", '{"source_id": "file:a"}')

    # With the cache all of it can still be told from the files
    result = app.info("Song")["result"]
    assert (result["lead_in_sec"], result["key"]["en"]) == (1.5, "C Major")
    assert "backing_voices" not in result

    app.trim("Song")
    result = app.info("Song")["result"]
    assert not {"lead_in_sec", "key", "backing_voices"} & set(result)
    assert [t["kind"] for t in result["preview"]] == ["instrumental", "main_vocal", "backing_vocal"]

    # Without stems it plays as before
    for name in song_cache.STEM_FILENAMES:
        (folder / name).unlink()
    assert [(t["kind"], t["lead_in_sec"]) for t in app.info("Song")["result"]["preview"]] == [("mmo", 0.0)]


def test_which_midi_a_song_has(app):
    app.separate("Song", "a", run_main_midi=False)
    result = app.info("Song")["result"]
    assert (result["has_midi"], result["has_main_midi"], result["has_backing_midi"]) == (True, False, True)


@pytest.mark.parametrize("bad", [None, True, "x", -1, [1], float("nan")])
def test_bad_marker_values_are_left_out(app, bad):
    app.separate("Song", "a", **NO_MIDI)
    app.trim("Song")
    _set(app.songs / "Song", lead_in_sec=bad, key=bad, backing_voices=bad)
    assert not {"lead_in_sec", "key", "backing_voices"} & set(app.info("Song")["result"])


def test_keys_are_read_back_in_any_language():
    from vopre_sidecar.music_key import KeyInfo, parse_key

    for tonic in range(12):
        for is_major in (True, False):
            key = KeyInfo(tonic, is_major)
            assert parse_key(key.code) == key
            assert all(parse_key(label) == key for label in i18n.in_each_language(lambda key=key: key.label).values())
    assert KeyInfo().code is None
    assert [parse_key(text) for text in (None, 5, "", "Unknown", "H major", "B# minor")] == [None] * 6

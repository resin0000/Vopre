"""The tempo chosen for a song: which one a job uses, when it is remembered, and where it is kept."""

import json
import os
import shutil
import threading
from types import SimpleNamespace

import numpy as np
import pretty_midi
import pytest
import soundfile as sf

from vopre_sidecar import pack_export, pipeline, song_cache
from vopre_sidecar.beat_grid import TempoGrid
from vopre_sidecar.midi_transcribe import _write_midi
from vopre_sidecar.song_delete import delete_song

SR = 8000
X2 = {"manual_bpm": 140.0, "remember_bpm": True}
STEMS_ONLY = {"run_main_midi": False, "run_backing_midi": False}


def _wav(path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    sf.write(path, np.zeros((SR, 2), dtype="float32"), SR)


def _marker(paths):
    """What the marker says about the source and the tempo; its other fields are in test_song_marker.py."""
    with open(paths.marker_path, encoding="utf-8") as f:
        return {name: value for name, value in json.load(f).items() if name in ("source_id", "bpm")}


def _set_marker(paths, **content):
    os.makedirs(paths.song_dir, exist_ok=True)
    with open(paths.marker_path, "w", encoding="utf-8") as f:
        json.dump(content, f)


@pytest.fixture
def song(tmp_path, monkeypatch):
    """The real pipeline without the models: the song "Song" of source "src-1", detected at 70 BPM."""
    out = tmp_path / "songs"
    out.mkdir()
    monkeypatch.setattr(song_cache, "BASE_OUTPUT_DIR", str(out))
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(tmp_path / "cache"))
    state = SimpleNamespace(
        paths=song_cache.SongPaths("Song"),
        other_dir=str(tmp_path / "other"),
        cancel=threading.Event(),
        cancel_at=None,
        separations=0,
    )

    def separate(_source_wav, _temp_dir, paths, progress=None, **_kwargs):
        state.separations += 1
        progress(0.1, "sep_karaoke", None)
        for target in (paths.raw_inst_target, paths.raw_main_target, paths.raw_backing_target):
            _wav(target)

    def main_midi(_audio, mid, midi_tempo, **_kwargs):
        _write_midi([pretty_midi.Instrument(0, name="Main_Vocal")], mid, midi_tempo)
        return [], None

    def backing_midi(_audio, mid, midi_tempo, **_kwargs):
        _write_midi([pretty_midi.Instrument(0, name="Backing")], mid, midi_tempo)
        return 1

    def video(*_args, **_kwargs):
        if state.cancel_at == "video":
            state.cancel.set()
        return None, False

    monkeypatch.setattr(pipeline, "probe_source", lambda _url, _file: ("Song", "src-1"))
    monkeypatch.setattr(pipeline, "prepare_source_wav", lambda *_args: str(tmp_path / "source.wav"))
    monkeypatch.setattr(pipeline, "separate_three_stems", separate)
    monkeypatch.setattr(pipeline, "detect_tempo_grid", lambda *_args, **_kwargs: TempoGrid(69.8, 0.5))
    monkeypatch.setattr(pipeline, "analyze_harmonic_chroma_with_blocks", lambda _path: ([1.0] + [0.0] * 11, []))
    monkeypatch.setattr(pipeline, "transcribe_main_vocal", main_midi)
    monkeypatch.setattr(pipeline, "transcribe_backing_vocal", backing_midi)
    monkeypatch.setattr(pipeline, "sync_video", video)
    _wav(str(tmp_path / "source.wav"))
    temp = tmp_path / "temp"
    temp.mkdir()

    def progress(_fraction, stage, _step=None):
        if stage == state.cancel_at:
            state.cancel.set()

    def start(cancel_at, midi):
        state.cancel.clear()
        state.cancel_at = cancel_at
        return pipeline.MidiSettings(export_formats=["rpp"], **(midi or {}))

    def redo(cancel_at=None, midi=None, **params):
        settings = start(cancel_at, midi)
        return pipeline.run_midi_only_pipeline(
            "Song", settings, str(temp), progress, state.cancel, dereverb=None, use_gpu_pref=False, **params
        )

    def process(cancel_at=None, midi=None, sep_mode="fast", **params):
        settings = start(cancel_at, midi)
        return pipeline.run_full_pipeline(
            None, "song.wav", sep_mode, True, settings, str(temp), progress, state.cancel,
            dereverb=None, use_gpu_pref=False, **params,
        )

    def mmo(**params):
        start(None, None)
        return pipeline.run_mmo_pipeline(
            None, None, "Song", None, str(temp), progress, state.cancel, use_gpu_pref=False, **params
        )

    state.redo, state.process, state.mmo = redo, process, mmo
    process()
    return state


# --- which tempo a job uses ---------------------------------------------------


def test_order_of_precedence():
    resolve = pack_export.resolve_midi_tempo
    assert resolve(69.8, 100, 140.0) == (100.0, "bpm.source.manual")
    assert resolve(69.8, 0, 140.0) == (140.0, "bpm.source.corrected")
    assert resolve(69.8, 19, 140.0) == (140.0, "bpm.source.corrected")
    assert resolve(69.8, 0, None) == (70.0, "bpm.source.detected")
    assert resolve(None, 0, None) == (120.0, "bpm.source.default")


def test_a_remembered_tempo_is_used_by_later_jobs(song):
    assert song.redo(midi=X2)["bpm"] == "140"
    assert _marker(song.paths) == {"source_id": "src-1", "bpm": 140.0}

    again = song.redo()
    assert again["bpm"] == "140"
    assert "corrected" in again["summary_md"]["en"]
    assert song.process()["bpm"] == "140", "the same file again"
    assert song.redo(midi={"manual_bpm": 90.0})["bpm"] == "90", "a typed tempo still wins"
    assert _marker(song.paths)["bpm"] == 140.0, "and is not remembered"


def test_a_stems_only_run_writes_its_project_at_the_corrected_tempo(song, monkeypatch):
    seen = []
    real = pipeline.write_exports_and_info

    def spy(*args, **kwargs):
        seen.append(kwargs.get("project_bpm"))
        return real(*args, **kwargs)

    monkeypatch.setattr(pipeline, "write_exports_and_info", spy)
    song.redo(**STEMS_ONLY)
    song.redo(midi=X2)
    song.redo(**STEMS_ONLY)
    assert [seen[0], seen[2]] == [70.0, 140.0]


# --- when it is remembered ----------------------------------------------------


def test_nothing_is_remembered_without_being_asked(song):
    song.redo(midi={"manual_bpm": 140.0})
    song.redo(midi={"manual_bpm": 0, "remember_bpm": True})
    assert _marker(song.paths) == {"source_id": "src-1"}


def test_choosing_the_detected_tempo_forgets_the_correction(song):
    song.redo(midi=X2)
    assert song.redo(midi={"manual_bpm": 70.0, "remember_bpm": True})["bpm"] == "70"
    assert _marker(song.paths) == {"source_id": "src-1"}


@pytest.mark.parametrize("stage", ["pad_stems", "main_midi", "backing_midi", "video", "export"])
def test_a_cancelled_job_remembers_nothing(song, stage):
    with pytest.raises(pipeline.PipelineCancelled) as cancelled:
        song.redo(cancel_at=stage, midi=X2)
    assert cancelled.value.stage == stage
    assert _marker(song.paths) == {"source_id": "src-1"}


@pytest.mark.parametrize("stage", ["pad_stems", "video", "export"])
def test_a_cancelled_stems_only_job_remembers_nothing(song, stage):
    with pytest.raises(pipeline.PipelineCancelled) as cancelled:
        song.redo(cancel_at=stage, midi=X2, **STEMS_ONLY)
    assert cancelled.value.stage == stage
    assert _marker(song.paths) == {"source_id": "src-1"}


def test_a_failed_job_keeps_the_earlier_correction(song, monkeypatch):
    song.redo(midi=X2)

    def fail(*_args, **_kwargs):
        raise OSError("disk full")

    monkeypatch.setattr(pipeline, "write_exports_and_info", fail)
    with pytest.raises(OSError, match="disk full"):
        song.redo(midi={"manual_bpm": 35.0, "remember_bpm": True})
    assert _marker(song.paths)["bpm"] == 140.0


def test_a_marker_that_cannot_be_written_does_not_fail_the_job(song, monkeypatch, capfd):
    real = open

    def refuse(path, mode="r", *args, **kwargs):
        if str(path).endswith(song_cache.SONG_MARKER) and "w" in mode:
            raise PermissionError(13, "read-only", str(path))
        return real(path, mode, *args, **kwargs)

    monkeypatch.setattr(song_cache, "open", refuse, raising=False)
    assert song.redo(midi=X2)["bpm"] == "140"
    assert "could not write" in capfd.readouterr().err


# --- where it is kept ---------------------------------------------------------


def test_the_marker_is_left_alone_when_nothing_changes(song):
    song.redo(midi=X2)
    os.utime(song.paths.marker_path, (1_000_000, 1_000_000))
    song.redo()
    assert os.path.getmtime(song.paths.marker_path) == 1_000_000


def test_an_mmo_job_keeps_the_correction(song):
    song.redo(midi=X2)
    song.mmo()
    assert _marker(song.paths)["bpm"] == 140.0
    song.mmo(output_dir=song.other_dir)
    assert _marker(song_cache.SongPaths("Song", song.other_dir))["bpm"] == 140.0


def test_another_source_drops_the_correction(song):
    song.redo(midi=X2)
    song_cache.mark_song_dir(song.paths, "src-2")
    assert _marker(song.paths) == {"source_id": "src-2"}


def test_a_song_whose_source_becomes_known_later_keeps_the_correction(song):
    _set_marker(song.paths, source_id=None, bpm=140.0)
    song_cache.mark_song_dir(song.paths, "src-1")
    assert _marker(song.paths) == {"source_id": "src-1", "bpm": 140.0}


@pytest.mark.parametrize("bad", ["140", None, True, 19.9, 400.1, float("nan"), float("inf"), [140], {}])
def test_bad_values_are_ignored(song, bad):
    _set_marker(song.paths, source_id="src-1", bpm=bad)
    assert song_cache.corrected_bpm(song.paths, "src-1") is None
    assert song.redo()["bpm"] == "70"


@pytest.mark.parametrize("text", ["", "{", "[]", "null", '"x"'])
def test_a_broken_marker_file_is_ignored(song, text):
    with open(song.paths.marker_path, "w", encoding="utf-8") as f:
        f.write(text)
    assert song.redo()["bpm"] == "70"
    assert _marker(song.paths) == {"source_id": "src-1"}


def test_the_last_folder_decides_when_the_song_moves(song):
    other = song_cache.SongPaths("Song", song.other_dir)
    song.redo(midi=X2)
    assert song.redo(output_dir=song.other_dir)["bpm"] == "140"
    assert _marker(other)["bpm"] == 140.0

    # Corrected back in the other folder: the first one's old correction must not return
    song.redo(output_dir=song.other_dir, midi={"manual_bpm": 70.0, "remember_bpm": True})
    assert _marker(song.paths)["bpm"] == 140.0
    assert song.redo(output_dir=os.path.dirname(song.paths.song_dir))["bpm"] == "70"
    assert _marker(song.paths) == {"source_id": "src-1"}


def test_without_the_last_folder_the_new_one_keeps_its_own(song):
    _set_marker(song_cache.SongPaths("Song", song.other_dir), source_id="src-1", bpm=140.0)
    os.remove(song.paths.marker_path)
    assert song.redo(output_dir=song.other_dir)["bpm"] == "140"


def test_new_separation_and_new_folder_in_one_job_keep_the_correction(song):
    song.redo(midi=X2)
    assert song.process(sep_mode="quality", output_dir=song.other_dir)["bpm"] == "140"
    assert song.separations == 2


def test_a_cancelled_separation_does_not_lose_the_way_to_the_last_folder(song):
    song.redo(midi=X2)
    for stage in ("prepare_audio", "sep_karaoke"):
        with pytest.raises(pipeline.PipelineCancelled) as cancelled:
            song.process(cancel_at=stage, sep_mode="quality", output_dir=song.other_dir)
        assert cancelled.value.stage == stage
        assert song_cache.load_meta(song.paths)["output_dir"] == os.path.dirname(song.paths.song_dir)
    assert song.process(sep_mode="quality", output_dir=song.other_dir)["bpm"] == "140"


def test_the_correction_survives_clearing_the_cache(song):
    song.redo(midi=X2)
    shutil.rmtree(song.paths.cache_dir)
    assert song.process()["bpm"] == "140"


def test_a_delete_that_keeps_files_resets_the_marker(song):
    song.redo(midi=X2)
    with open(os.path.join(song.paths.song_dir, "my take.wav"), "wb") as f:
        f.write(b"x")
    assert delete_song("Song", song.paths.song_dir) == ["my take.wav"]
    assert _marker(song.paths) == {"source_id": "src-1"}
    assert song.process()["bpm"] == "70"

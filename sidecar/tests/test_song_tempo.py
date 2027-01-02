"""The tempo chosen for a song: which one a job uses, when it is remembered, and where it is kept.
Also that a job for one MIDI file keeps in step with the other one."""

import json
import os
import shutil
import threading
from types import SimpleNamespace

import numpy as np
import pretty_midi
import pytest
import soundfile as sf

from vopre_sidecar import file_locks, pack_export, pipeline, song_cache
from vopre_sidecar.beat_grid import TempoGrid
from vopre_sidecar.midi_transcribe import _write_midi
from vopre_sidecar.song_delete import delete_song
from vopre_sidecar.user_errors import UserError

SR = 8000
X2 = {"manual_bpm": 140.0, "remember_bpm": True}
STEMS_ONLY = {"run_main_midi": False, "run_backing_midi": False}


def _wav(path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    sf.write(path, np.zeros((SR, 2), dtype="float32"), SR)


def _silence(wav):
    """Seconds that a job put before a stem; the raw ones are all one second long."""
    return sf.info(wav).duration - 1.0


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
        notes=True,
        first_beat=0.5,
    )

    def separate(_source_wav, _temp_dir, paths, progress=None, **_kwargs):
        state.separations += 1
        progress(0.1, "sep_karaoke", None)
        for target in (paths.raw_inst_target, paths.raw_main_target, paths.raw_backing_target):
            _wav(target)

    def write_midi(name, audio, mid, midi_tempo):
        """One note where the singing starts: after the silence that the job put before the stem."""
        track = pretty_midi.Instrument(0, name=name)
        if state.notes:
            start = _silence(audio)
            track.notes.append(pretty_midi.Note(100, 60, start, start + 0.5))
        _write_midi([track], mid, midi_tempo)

    def main_midi(audio, mid, midi_tempo, **_kwargs):
        write_midi("Main_Vocal", audio, mid, midi_tempo)
        return [], None

    def backing_midi(audio, mid, midi_tempo, **_kwargs):
        write_midi("Backing", audio, mid, midi_tempo)
        return 1

    def video(*_args, **_kwargs):
        if state.cancel_at == "video":
            state.cancel.set()
        return None, False

    monkeypatch.setattr(pipeline, "probe_source", lambda _url, _file: ("Song", "src-1"))
    monkeypatch.setattr(pipeline, "prepare_source_wav", lambda *_args: str(tmp_path / "source.wav"))
    monkeypatch.setattr(pipeline, "separate_three_stems", separate)
    monkeypatch.setattr(pipeline, "detect_tempo_grid", lambda *_args, **_kwargs: TempoGrid(69.8, state.first_beat))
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
        seen.append(kwargs.get("bpm"))
        return real(*args, **kwargs)

    monkeypatch.setattr(pipeline, "write_exports_and_info", spy)
    song.redo(**STEMS_ONLY)
    song.redo(midi=X2)
    song.redo(**STEMS_ONLY)
    assert [seen[0], seen[2]] == [70.0, 140.0]


def test_a_stems_only_run_with_a_project_file_lines_up_bar_one(song):
    result = song.redo(**STEMS_ONLY)  # the fixture asks for .rpp
    assert (result["bpm"], round(result["pad_sec"], 2)) == ("70", 2.93)
    assert _stems_lead_in(song.paths) == 2.93
    assert "BPM" in result["summary_md"]["en"]


def test_a_stems_only_run_without_a_project_file_reports_tempo_and_key_unpadded(song, tmp_path):
    result = pipeline.run_midi_only_pipeline(
        "Song", pipeline.MidiSettings(export_formats=[]), str(tmp_path / "temp"), lambda *_args: None,
        song.cancel, dereverb=None, use_gpu_pref=False, **STEMS_ONLY,
    )
    assert (result["bpm"], result["pad_sec"]) == ("70", 0.0)
    assert result["key"]["en"]
    assert "**BPM**: 70" in result["summary_md"]["en"]
    assert _stems_lead_in(song.paths) == 0.0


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


# --- one MIDI file made again, the other one kept -----------------------------

ONLY = {"main": {"run_backing_midi": False}, "backing": {"run_main_midi": False}}
one_part = pytest.mark.parametrize("part", ONLY)
AT_150 = {"manual_bpm": 150.0}
AT_90 = {"manual_bpm": 90.0}


def _all_fields(paths):
    with open(paths.marker_path, encoding="utf-8") as f:
        return json.load(f)


def _midi(path):
    """(tempo, start of the first note) of a MIDI file."""
    midi = pretty_midi.PrettyMIDI(path)
    return round(midi.get_tempo_changes()[1][0], 2), round(midi.instruments[0].notes[0].start, 2)


def _stems_lead_in(paths):
    (lead_in,) = {round(_silence(stem), 2) for stem in (paths.out_inst, paths.out_main, paths.out_backing)}
    assert round(_all_fields(paths)["lead_in_sec"], 2) == lead_in
    return lead_in


def _in_step(paths):
    """The (tempo, lead-in) that both MIDI files, the stems and the marker share."""
    main = _midi(paths.main_mid)
    assert _midi(paths.backing_mid) == main
    assert _stems_lead_in(paths) == main[1]
    assert round(_all_fields(paths)["midi_lead_in_sec"], 2) == main[1]
    return main


def _made_and_kept(paths, part):
    return (paths.main_mid, paths.backing_mid) if part == "main" else (paths.backing_mid, paths.main_mid)


def _snapshot(paths):
    return {
        os.path.join(folder, name): (os.stat(os.path.join(folder, name)).st_mtime_ns, _read(os.path.join(folder, name)))
        for top in (paths.song_dir, paths.cache_dir)
        for folder, _, names in os.walk(top)
        for name in names
    }


def _read(path):
    with open(path, "rb") as f:
        return f.read()


def _refused(song, job, **params):
    """The error of a job that must stop before it names the song or writes anything."""
    before, named = _snapshot(song.paths), []
    with pytest.raises(UserError) as refused:
        job(on_song=lambda *names: named.append(names), **params)
    assert named == []
    assert _snapshot(song.paths) == before
    return refused.value


@one_part
def test_one_part_without_a_tempo_uses_that_of_the_kept_file(song, part):
    song.redo(midi=X2)
    song.redo(midi=AT_150)
    made, kept = _made_and_kept(song.paths, part)
    before = _read(kept)
    os.remove(made)

    result = song.redo(**ONLY[part])
    assert _in_step(song.paths) == (150.0, 1.1)
    assert _read(kept) == before
    assert result["bpm"] == "150"
    assert "same as the other MIDI" in result["summary_md"]["en"]
    assert _marker(song.paths)["bpm"] == 140.0, "the corrected tempo stays for jobs that make both"
    assert song.redo()["bpm"] == "140"


@one_part
@pytest.mark.parametrize(("first", "typed"), [(150.0, 150.0), (123.45, 123.454)])
def test_the_tempo_of_the_kept_file_can_be_typed(song, part, first, typed):
    song.redo(midi={"manual_bpm": first})
    os.remove(_made_and_kept(song.paths, part)[0])
    result = song.redo(midi={"manual_bpm": typed}, **ONLY[part])
    assert _in_step(song.paths)[0] == first
    assert "manual" in result["summary_md"]["en"]


@one_part
def test_one_part_at_another_tempo_is_refused(song, part):
    song.redo(midi=AT_150)
    error = _refused(song, song.redo, midi={"manual_bpm": 90.0, "remember_bpm": True}, **ONLY[part])
    assert (error.key, error.values) == ("error.tempo_differs", {"bpm": "150"})
    assert _in_step(song.paths) == (150.0, 1.1)


@one_part
def test_a_new_job_at_another_tempo_is_refused_before_the_separation(song, part):
    song.redo(midi=AT_150)
    error = _refused(song, song.process, midi=AT_90, sep_mode="quality", **ONLY[part])
    assert (error.key, error.values) == ("error.tempo_differs", {"bpm": "150"})
    assert song.separations == 1


@one_part
def test_a_new_separation_keeps_the_lead_in_of_the_kept_file(song, part):
    song.redo(midi=AT_150)
    os.remove(_made_and_kept(song.paths, part)[0])
    song.first_beat = 0.3
    assert song.process(sep_mode="quality", **ONLY[part])["pad_sec"] == 1.1
    assert song.separations == 2
    assert _in_step(song.paths) == (150.0, 1.1)


@one_part
@pytest.mark.parametrize("marked", [None, "1.1", -1, True, float("nan")])
def test_the_lead_in_is_worked_out_when_the_marker_does_not_have_it(song, part, marked):
    song.redo(midi=AT_150)
    fields = _all_fields(song.paths)
    del fields["midi_lead_in_sec"]
    _set_marker(song.paths, **fields, **({} if marked is None else {"midi_lead_in_sec": marked}))
    song.first_beat = 0.3
    song.process(sep_mode="quality", **ONLY[part])
    made, kept = _made_and_kept(song.paths, part)
    assert (_midi(made), _midi(kept)) == ((150.0, 1.3), (150.0, 1.1))
    assert _stems_lead_in(song.paths) == 1.3
    assert _all_fields(song.paths)["midi_lead_in_sec"] == 1.3


@one_part
def test_jobs_without_midi_do_not_lose_the_lead_in_of_the_midi(song, part):
    song.redo(midi=AT_150)
    song.first_beat = 0.3
    song.process(sep_mode="quality", **STEMS_ONLY)
    song.mmo()
    assert _stems_lead_in(song.paths) == 3.13  # the project's own tempo, 70 BPM, lines up bar 1
    assert _all_fields(song.paths)["midi_lead_in_sec"] == 1.1
    song.redo(**ONLY[part])
    assert _in_step(song.paths) == (150.0, 1.1)


@pytest.mark.parametrize(
    ("stage", "left"), [("analyze_key", 1.1), ("pad_stems", 1.1), ("main_midi", None), ("backing_midi", None)]
)
def test_a_cancelled_job_leaves_no_wrong_lead_in_of_the_midi(song, stage, left):
    song.redo(midi=AT_150)
    song.first_beat = 0.3
    with pytest.raises(pipeline.PipelineCancelled) as cancelled:
        song.process(cancel_at=stage, midi=AT_90, sep_mode="quality")
    assert cancelled.value.stage == stage
    assert _all_fields(song.paths).get("midi_lead_in_sec") == left
    assert _midi(song.paths.main_mid) == ((150.0, 1.1) if left else (90.0, 2.37))
    song.redo(midi=AT_90)
    assert _in_step(song.paths) == (90.0, 2.37)


@one_part
def test_a_cancelled_job_for_one_part_leaves_the_lead_in_that_is_still_right(song, part):
    song.redo(midi=AT_150)
    with pytest.raises(pipeline.PipelineCancelled):
        song.redo(cancel_at=f"{part}_midi", **ONLY[part])
    assert _in_step(song.paths) == (150.0, 1.1)


@one_part
def test_a_folder_without_the_other_midi_takes_any_tempo(song, part):
    song.redo(midi=AT_150)
    before = _snapshot(song.paths)
    song.redo(midi=AT_90, output_dir=song.other_dir, **ONLY[part])
    other = song_cache.SongPaths("Song", song.other_dir)
    made, missing = _made_and_kept(other, part)
    assert _midi(made) == (90.0, 2.17)
    assert not os.path.exists(missing)
    assert _stems_lead_in(other) == 2.17
    after = _snapshot(song.paths)
    assert {p: after[p] for p in before if p.startswith(song.paths.song_dir)} == {
        p: content for p, content in before.items() if p.startswith(song.paths.song_dir)
    }


@one_part
@pytest.mark.parametrize("kept_file", [b"not midi", b"", "no notes"])
def test_a_kept_file_that_says_nothing_does_not_count(song, part, kept_file):
    song.notes = kept_file != "no notes"
    song.redo(midi=AT_150)
    song.notes = True
    made, kept = _made_and_kept(song.paths, part)
    if kept_file != "no notes":
        with open(kept, "wb") as f:
            f.write(kept_file)
    assert song.redo(**ONLY[part])["bpm"] == "70"
    song.redo(midi=AT_90, **ONLY[part])
    assert _midi(made) == (90.0, 2.17)
    assert _stems_lead_in(song.paths) == 2.17


@one_part
def test_a_kept_file_that_is_locked(song, part, monkeypatch):
    song.redo(midi=AT_150)
    kept = _made_and_kept(song.paths, part)[1]
    tries, locked_for = [], 1000

    def locked(path, *args, **kwargs):
        if path == kept and len(tries) < locked_for:
            tries.append(path)
            raise PermissionError(13, "in use", path)
        return open(path, *args, **kwargs)

    monkeypatch.setattr(pipeline, "open", locked, raising=False)
    monkeypatch.setattr(file_locks, "LOCK_WAIT_SEC", 0.2)
    for job in (song.redo, song.process):
        error = _refused(song, job, midi=AT_90, **ONLY[part])
        assert (error.key, error.values) == ("error.file_in_use", {"path": kept})
    assert len(tries) > 2

    # It lets go in time
    tries.clear()
    locked_for = 2
    assert _refused(song, song.redo, midi=AT_90, **ONLY[part]).key == "error.tempo_differs"

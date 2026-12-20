"""Dettato harmony engine: the fill-in gate (pure logic, no model or audio) and the ghost check."""

import numpy as np
import pretty_midi
import pytest

from vopre_sidecar import backing_dettato as bd
from vopre_sidecar.midi_transcribe import _is_ghost_candidate


def note(pitch, start, end, velocity=85):
    return pretty_midi.Note(velocity=velocity, pitch=pitch, start=start, end=end)


def fill(voices, cands, supports=None, ghost=False):
    supports = [0.8] * len(cands) if supports is None else supports
    return bd.fill_in_voices(voices, cands, supports, lambda cand, nearby: ghost)


@pytest.fixture
def skeleton():
    # voice 1 above voice 2, both singing 60/64 style lines
    return [[note(67, 0.0, 1.0), note(69, 2.0, 3.0)], [note(60, 0.0, 1.0), note(62, 2.0, 3.0)]]


def test_fill_in_adds_a_good_candidate_and_never_touches_the_skeleton(skeleton):
    before = [[(n.pitch, n.start, n.end) for n in lane] for lane in skeleton]
    cand = note(65, 1.2, 1.8)  # between the voices, in the gap of both
    voices, stats = fill(skeleton, [cand])
    assert stats["added"] == 1
    assert [[(n.pitch, n.start, n.end) for n in lane] for lane in skeleton] == before  # input list untouched
    assert sum(len(lane) for lane in voices) == 5
    added = [n for lane in voices for n in lane if n.pitch == 65]
    assert len(added) == 1 and (added[0].start, added[0].end) == (1.2, 1.8)


@pytest.mark.parametrize(
    ("cand", "support", "reason"),
    [
        (note(65, 1.2, 1.28), 0.9, "short"),  # under 0.12 s
        (note(65, 1.2, 1.8), 0.2, "weak"),  # little energy in the audio
        (note(65, 1.2, 1.8), float("nan"), "weak"),  # outside the analysed range
        (note(68, 0.1, 0.9), 0.9, "covered"),  # skeleton already has 67 there (within a semitone)
    ],
)
def test_fill_in_gates(skeleton, cand, support, reason):
    voices, stats = fill(skeleton, [cand], [support])
    assert stats[reason] == 1 and stats["added"] == 0
    assert sum(len(lane) for lane in voices) == 4


def test_fill_in_rejects_ghosts(skeleton):
    voices, stats = fill(skeleton, [note(65, 1.2, 1.8)], ghost=True)
    assert stats["ghost"] == 1 and stats["added"] == 0


def test_fill_in_needs_a_free_lane_without_crossing(skeleton):
    # Sounding together with both voices: every lane is busy
    _, stats = fill(skeleton, [note(64, 0.2, 0.9)])
    assert stats["no_lane"] == 1
    # Free lane, but it would sit above the higher voice's note while being assigned below it
    one_lane = [[note(60, 0.0, 3.0)], []]
    _, stats = fill(one_lane, [note(55, 0.5, 1.0)])  # lane 2 (index 1) is below voice 1: fits
    assert stats["added"] == 1
    _, stats = fill(one_lane, [note(70, 0.5, 1.0)])  # goes to lane 1 only if free; lane 1 busy, lane 2 would cross
    assert stats["no_lane"] == 1


def test_fill_in_keeps_voice_leading_smooth(skeleton):
    # Free in voice 1 between 1.0 and 2.0, but 8 semitones from the note before and after: too big a leap
    voices, stats = fill(skeleton, [note(75, 1.2, 1.8)])
    assert stats["added"] == 0 and stats["no_lane"] == 1


def test_is_ghost_candidate_follows_the_harmonic_filter():
    low = note(60, 0.0, 1.0, velocity=85)
    assert _is_ghost_candidate(note(72, 0.0, 1.0, velocity=40), [low])  # weak octave above a strong note
    assert not _is_ghost_candidate(note(72, 0.0, 1.0, velocity=80), [low])
    assert not _is_ghost_candidate(note(72, 5.0, 6.0, velocity=40), [low])  # not sounding together


def test_note_support_is_nan_outside_the_range(tmp_path):
    import soundfile as sf

    sr = 22050
    t = np.arange(sr) / sr
    sf.write(tmp_path / "a.wav", 0.5 * np.sin(2 * np.pi * 440.0 * t), sr)  # A4 = MIDI 69
    notes = [note(69, 0.2, 0.8), note(62, 0.2, 0.8), note(100, 0.2, 0.8)]
    s = bd.note_support(str(tmp_path / "a.wav"), notes)
    assert s[0] > 0.8 and s[1] < 0.3 and np.isnan(s[2])


def test_catalog_files_are_pinned_and_complete():
    files = bd.catalog_files()
    assert len(files) == 4 and all(len(f["sha256"]) == 64 and f["size"] > 0 for f in files)
    assert all("/resolve/" in f["url"] and f["path"].startswith("dettato/") for f in files)


def test_velocities_follow_the_evidence_ranking_and_the_reference_distribution():
    reference = list(range(40, 120, 4))  # 20 notes, 40..116
    scores = [0.9, 0.5, 0.7, 0.95]
    supports = [0.8, 0.2, 0.5, 0.9]
    v = bd.velocities_from_evidence(scores, supports, reference)
    assert list(np.argsort(v)) == [1, 2, 0, 3]  # ranking of the evidence is kept
    assert v.min() == 40 and v.max() == 116  # ends of the reference distribution
    assert v.dtype.kind == "i"


def test_velocities_combine_both_sources():
    # Notes 0 and 1: the model score and the audio support disagree symmetrically, so they tie in the middle;
    # note 3 is high on both, note 2 low on both
    v = bd.velocities_from_evidence([0.7, 0.5, 0.1, 0.9], [0.5, 0.7, 0.1, 0.9], list(range(40, 120, 4)))
    assert v[3] > v[0] == v[1] > v[2]


def test_velocities_handle_nan_support_ties_and_tiny_inputs():
    assert len(bd.velocities_from_evidence([], [], [])) == 0
    only = bd.velocities_from_evidence([0.7], [float("nan")], [])
    assert 1 <= only[0] <= 127
    v = bd.velocities_from_evidence([0.5] * 5, [0.4] * 5, [])  # all tied
    assert len(set(v.tolist())) == 1
    v = bd.velocities_from_evidence([0.9, 0.2, 0.6], [float("nan")] * 3, list(range(40, 120, 4)))
    assert v[0] > v[2] > v[1]  # no usable support: the model score alone orders them


def test_velocities_fall_back_when_the_reference_is_too_small():
    v = bd.velocities_from_evidence([0.1, 0.5, 0.9], [0.1, 0.5, 0.9], [100, 110])  # fewer than 10 reference notes
    assert v[0] == 35 and v[2] == 113  # the built-in distribution, not the two stray values


def test_assign_velocities_replaces_the_stored_scores(tmp_path):
    import soundfile as sf

    sr = 22050
    t = np.arange(sr) / sr
    sf.write(tmp_path / "a.wav", 0.5 * np.sin(2 * np.pi * 440.0 * t), sr)
    notes = [note(69, 0.2, 0.8, velocity=int(0.9 * 127)), note(62, 0.2, 0.8, velocity=int(0.9 * 127))]
    bd.assign_velocities(notes, str(tmp_path / "a.wav"), list(range(40, 120, 4)))
    assert notes[0].velocity > notes[1].velocity  # same model score, but only A4 has energy in the audio


def test_reference_velocities_keep_only_long_audible_candidates():
    cands = [note(60, 0, 1, 90), note(62, 0, 0.05, 40), note(64, 0, 1, 50), note(65, 0, 1, 70), note(67, 0, 1, 80)]
    supports = [0.9, 0.9, 0.2, float("nan"), 0.45]  # short / weak / outside the analysed range are left out
    assert bd.reference_velocities(cands, supports) == [90, 80]
    assert bd.reference_velocities([], []) == []

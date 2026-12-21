"""Backing vocal filter tests: pitch-specific CQT main-vocal bleed removal."""

import wave

import librosa
import numpy as np
import pretty_midi

from vopre_sidecar import backing_filter as bf


SR = 22050


def _note(pitch, start, end, velocity=85):
    return pretty_midi.Note(velocity=velocity, pitch=pitch, start=start, end=end)


def _write_wav(path, segments):
    """Render (pitch, start, end, amp) sine-wave notes into a 16-bit mono WAV."""
    total_sec = max((end for _, _, end, _ in segments), default=1.0) + 0.5
    n_samples = int(np.ceil(total_sec * SR))
    y = np.zeros(n_samples, dtype=np.float64)
    for pitch, start, end, amp in segments:
        i0 = max(0, int(start * SR))
        i1 = min(n_samples, int(end * SR))
        if i1 <= i0:
            continue
        t = np.arange(i1 - i0, dtype=np.float64) / SR
        freq = float(librosa.midi_to_hz(pitch))
        y[i0:i1] += amp * np.sin(2.0 * np.pi * freq * t)
    pcm = np.clip(y * 32767.0, -32768, 32767).astype("<i2")
    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        wf.writeframes(pcm.tobytes())


def test_remove_main_bleed_enabled_by_default():
    assert bf.REMOVE_MAIN_BLEED is True


def test_unison_bleed_removed_even_under_louder_harmony(tmp_path):
    """A quiet unison reverb bleed must be dropped even when a loud real harmony raises full-band RMS."""
    main_wav = tmp_path / "main.wav"
    back_wav = tmp_path / "back.wav"

    # Main sings C#5 (73) strongly; backing has loud A4 (69) + 6% C#5 bleed.
    _write_wav(main_wav, [(73, 0.2, 1.2, 0.50)])
    _write_wav(back_wav, [(69, 0.2, 1.2, 0.60), (73, 0.2, 1.2, 0.03)])

    main_notes = [_note(73, 0.2, 1.2)]
    back_notes = [_note(69, 0.2, 1.2), _note(73, 0.2, 1.2)]

    kept = bf._remove_main_vocal_bleed(back_notes, main_notes, str(back_wav), str(main_wav))
    assert [n.pitch for n in kept] == [69]


def test_phrase_safeguard_protects_real_unison_dip_and_drops_bleed_phrase(tmp_path):
    """Gray-zone [0.12, 0.20) notes stay inside a loud unison phrase, but drop when surrounding notes are weak."""
    main_wav = tmp_path / "main.wav"
    back_real = tmp_path / "back_real.wav"
    back_bleed = tmp_path / "back_bleed.wav"

    slots = [(72, 0.2, 0.7), (74, 0.9, 1.4), (76, 1.6, 2.1)]
    _write_wav(main_wav, [(p, s, e, 0.50) for p, s, e in slots])
    main_notes = [_note(p, s, e) for p, s, e in slots]
    back_notes = [_note(p, s, e) for p, s, e in slots]

    # Real double-track phrase: 0.35x neighbors protect the 0.15x dip in the middle.
    _write_wav(
        back_real,
        [(72, 0.2, 0.7, 0.175), (74, 0.9, 1.4, 0.075), (76, 1.6, 2.1, 0.175)],
    )
    kept_real = bf._remove_main_vocal_bleed(back_notes, main_notes, str(back_real), str(main_wav))
    assert [n.pitch for n in kept_real] == [72, 74, 76]

    # Gray-zone bleed phrase: all around 0.15x -> phrase median < 0.20 -> all dropped.
    _write_wav(
        back_bleed,
        [(72, 0.2, 0.7, 0.075), (74, 0.9, 1.4, 0.075), (76, 1.6, 2.1, 0.075)],
    )
    kept_bleed = bf._remove_main_vocal_bleed(back_notes, main_notes, str(back_bleed), str(main_wav))
    assert kept_bleed == []


def test_short_semitone_bleed_dropped_while_long_or_loud_kept(tmp_path):
    """Short (<0.40s) weak (<0.14x) semitone vibrato shadows drop; genuine long or loud semitones stay."""
    main_wav = tmp_path / "main.wav"
    back_wav = tmp_path / "back.wav"

    _write_wav(
        main_wav,
        [(73, 0.2, 1.0, 0.50), (73, 1.5, 2.5, 0.50), (73, 3.0, 4.0, 0.50)],
    )
    _write_wav(
        back_wav,
        [
            (74, 0.3, 0.55, 0.025),  # short (0.25s) + weak (0.05x) -> drop
            (74, 1.5, 2.2, 0.025),   # long (0.70s) -> keep
            (74, 3.1, 3.35, 0.20),   # short (0.25s) + loud (0.40x) -> keep
        ],
    )
    main_notes = [_note(73, 0.2, 1.0), _note(73, 1.5, 2.5), _note(73, 3.0, 4.0)]
    back_notes = [_note(74, 0.3, 0.55), _note(74, 1.5, 2.2), _note(74, 3.1, 3.35)]

    kept = bf._remove_main_vocal_bleed(back_notes, main_notes, str(back_wav), str(main_wav))
    assert [(round(n.start, 2), round(n.end, 2)) for n in kept] == [(1.5, 2.2), (3.1, 3.35)]


def test_stereo_bandpass_reuse_matches_direct_calls(tmp_path):
    """Precomputed bandpass L/R yields the exact same stereo width and per-note pans as loading per call."""
    from vopre_sidecar.voice_assign import _compute_note_pans

    wav_path = tmp_path / "stereo.wav"
    n_samples = int(1.5 * SR)
    t = np.arange(n_samples, dtype=np.float64) / SR
    sig = 0.4 * np.sin(2.0 * np.pi * 440.0 * t)
    stereo = np.stack([0.8 * sig, 0.2 * sig], axis=1)
    pcm = np.clip(stereo * 32767.0, -32768, 32767).astype("<i2")
    with wave.open(str(wav_path), "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        wf.writeframes(pcm.tobytes())

    notes = [_note(69, 0.2, 1.0)]
    spans = [(0.2, 1.0)]
    filtered = bf._bandpass_stereo_lr(str(wav_path))
    assert filtered is not None
    assert bf._stereo_width(str(wav_path), spans, filtered_lr=filtered) == bf._stereo_width(str(wav_path), spans)
    assert _compute_note_pans(str(wav_path), notes, filtered_lr=filtered) == _compute_note_pans(str(wav_path), notes)


def test_cqt_rel_reuse_matches_note_support(tmp_path):
    from vopre_sidecar import backing_dettato as bd

    wav_path = tmp_path / "tone.wav"
    _write_wav(wav_path, [(69, 0.1, 0.8, 0.4)])
    notes = [_note(69, 0.1, 0.8), _note(72, 0.1, 0.8)]
    rel = bd._semitone_rel_cqt(str(wav_path))
    np.testing.assert_allclose(
        bd.note_support(str(wav_path), notes, cqt_rel=rel),
        bd.note_support(str(wav_path), notes),
        equal_nan=True,
    )

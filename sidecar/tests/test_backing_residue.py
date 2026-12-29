"""A backing stem holding only leaked lead vocal must not become harmony MIDI."""

import numpy as np
import pretty_midi
import soundfile as sf

from vopre_sidecar import midi_transcribe as mt

SR = 22050


def _tone(path, level_db):
    t = np.arange(SR * 2) / SR
    sf.write(path, (10 ** (level_db / 20)) * np.sin(2 * np.pi * 440 * t), SR, subtype="FLOAT")
    return str(path)


def test_only_a_far_quieter_stem_counts_as_residue(tmp_path):
    main = _tone(tmp_path / "main.wav", -10)
    assert mt.backing_is_residue(_tone(tmp_path / "residue.wav", -53), main)
    assert not mt.backing_is_residue(_tone(tmp_path / "harmony.wav", -30), main)


def test_a_silent_lead_does_not_hide_the_harmony(tmp_path):
    main = _tone(tmp_path / "main.wav", -200)
    assert not mt.backing_is_residue(_tone(tmp_path / "harmony.wav", -30), main)


def test_residue_gives_an_empty_midi(tmp_path):
    out = tmp_path / "backing.mid"
    voices = mt.transcribe_backing_vocal(
        _tone(tmp_path / "residue.wav", -53), str(out), 120.0, main_audio_path=_tone(tmp_path / "main.wav", -10)
    )
    assert voices == 0
    assert not any(i.notes for i in pretty_midi.PrettyMIDI(str(out)).instruments)

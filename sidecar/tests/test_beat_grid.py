"""The tempo written to the MIDI and how it is shown."""

from vopre_sidecar import beat_grid, pack_export


def test_detected_bpm_rounds_to_the_nearest_integer():
    assert pack_export.resolve_midi_tempo(149.92) == (150.0, "bpm.source.detected")
    assert pack_export.resolve_midi_tempo(200.32) == (200.0, "bpm.source.detected")
    assert pack_export.resolve_midi_tempo(149.92, 128.5) == (128.5, "bpm.source.manual")
    assert pack_export.resolve_midi_tempo(0) == (120.0, "bpm.source.default")
    assert beat_grid.fmt_bpm(150.0) == "150"


def test_tempo_alt_bpm():
    assert beat_grid.tempo_alt_bpm(164.0) == ("half", 82.0)
    assert beat_grid.tempo_alt_bpm(72.0) == ("double", 144.0)
    assert beat_grid.tempo_alt_bpm(120.0) == (None, None)

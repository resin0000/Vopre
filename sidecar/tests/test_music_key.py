"""The key of a song, and the parts where it changes."""

import numpy as np
import pretty_midi

from vopre_sidecar import midi_transcribe as mt
from vopre_sidecar import music_key as mk
from vopre_sidecar import vocal_postproc as vp


def test_key_modulation_detection_and_scale_at_time():
    # 12 blocks in C major, followed by 6 blocks modulated +1 semitone to C# major
    c_maj = mk._KEY_TEMPLATES[True][0]
    cs_maj = np.roll(c_maj, 1).tolist()
    blocks = [list(c_maj)] * 12 + [cs_maj] * 6
    global_key = mk.KeyInfo(0, True)

    steady_segs = mk.estimate_key_segments([list(c_maj)] * 18, global_key, block_sec=4.0, pad_sec=1.0)
    assert steady_segs == []

    mod_segs = mk.estimate_key_segments(blocks, global_key, block_sec=4.0, pad_sec=1.0)
    assert len(mod_segs) == 1
    s, e, k = mod_segs[0]
    assert s >= 45.0
    assert e <= 74.0
    assert k.scale_pitch_classes == mk.KeyInfo(1, True).scale_pitch_classes

    scale_segs = [(s, e, k.scale_pitch_classes)]
    assert vp.scale_at_time(10.0, global_key.scale_pitch_classes, scale_segs) == global_key.scale_pitch_classes
    assert vp.scale_at_time(60.0, global_key.scale_pitch_classes, scale_segs) == k.scale_pitch_classes

    # Backing out-of-scale weak filter respects modulated segment
    notes = [
        pretty_midi.Note(40, 61, 10.0, 10.15),  # C# weak in C major -> dropped
        pretty_midi.Note(40, 61, 60.0, 60.15),  # C# weak in C# major -> kept
        pretty_midi.Note(95, 60, 10.0, 10.50),  # reference loud note
    ]
    kept = mt._filter_out_of_scale_weak_notes(notes, global_key.scale_pitch_classes, scale_segments=scale_segs)
    assert [(n.pitch, n.start) for n in kept] == [(61, 60.0), (60, 10.0)]

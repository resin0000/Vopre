import xml.etree.ElementTree as ET
import zipfile

import pretty_midi

from vopre_sidecar.dawproject_export import generate_dawproject


def _write_mid(path, names):
    pm = pretty_midi.PrettyMIDI(initial_tempo=70)
    for name in names:
        inst = pretty_midi.Instrument(program=0, name=name)
        inst.notes.append(pretty_midi.Note(velocity=90, pitch=60, start=2.0, end=3.5))
        pm.instruments.append(inst)
    pm.write(str(path))


def test_midi_tracks_are_named_and_timed_in_seconds(tmp_path):
    main, backing, out = tmp_path / "main.mid", tmp_path / "backing.mid", tmp_path / "song.dawproject"
    _write_mid(main, ["Main_Vocal"])
    _write_mid(backing, ["Backing_Voice_1", "Backing_Voice_2"])
    tracks = [("04_Main_Vocal", str(main), "#FB923C"), ("05_Backing_Vocal", str(backing), "#34D399")]

    generate_dawproject("song", str(out), [], tracks, 70.0)

    with zipfile.ZipFile(out) as zf:
        project = ET.fromstring(zf.read("project.xml"))
    assert [t.get("name") for t in project.iter("Track")] == [
        "04_Main_Vocal_MIDI",
        "05_Backing_Vocal_MIDI_1",
        "05_Backing_Vocal_MIDI_2",
    ]
    assert {n.get("timeUnit") for n in project.iter("Notes")} == {"seconds"}
    note = next(project.iter("Note"))
    assert abs(float(note.get("time")) - 2.0) < 0.01
    assert abs(float(note.get("duration")) - 1.5) < 0.01

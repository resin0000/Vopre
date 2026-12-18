"""歌聲合成器專案匯出單元測試（USTX / SVP / VSQX + F0Curve 音高曲線 + 多聲部）。"""
import json
import os
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET

import numpy as np
import pretty_midi
import yaml

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "src"))

from synth_export import export_svp, export_ustx, export_vsqx
from vocal_postproc import F0Curve


def _make_midi(path, tracks_spec, lyrics_spec=None):
    pm = pretty_midi.PrettyMIDI(initial_tempo=120.0)
    for name, notes in tracks_spec:
        inst = pretty_midi.Instrument(program=0, name=name)
        for s, e, p, v in notes:
            inst.notes.append(pretty_midi.Note(velocity=v, pitch=p, start=s, end=e))
        pm.instruments.append(inst)
    for t, text in (lyrics_spec or []):
        pm.lyrics.append(pretty_midi.Lyric(text=text, time=t))
    pm.write(path)


def _make_f0_curve(duration_sec=2.0):
    dt = 0.01
    n = int(round(duration_sec / dt))
    t = np.arange(n, dtype=np.float32) * dt
    midi = np.full(n, np.nan, dtype=np.float32)
    voiced = np.zeros(n, dtype=bool)
    # Note 1: 0.0..0.5s around MIDI 60 with +30 cents vibrato
    m1 = (t >= 0.0) & (t < 0.5)
    midi[m1] = 60.0 + 0.3 * np.sin(2.0 * np.pi * 5.0 * t[m1])
    voiced[m1] = True
    # Note 2: 0.5..1.0s around MIDI 64 with +25 cents bend
    m2 = (t >= 0.5) & (t < 1.0)
    midi[m2] = 64.25
    voiced[m2] = True
    return F0Curve(time_step_sec=dt, midi_pitch=midi, voiced_mask=voiced)


class SynthExportTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.main_mid = os.path.join(self.tmp.name, "04_Main_Vocal.mid")
        self.backing_mid = os.path.join(self.tmp.name, "05_Backing_Vocal.mid")
        _make_midi(
            self.main_mid,
            [("Main_Vocal", [(0.0, 0.5, 60, 100), (0.5, 1.0, 64, 96)])],
            lyrics_spec=[(0.0, "la"), (0.5, "-")],
        )
        _make_midi(
            self.backing_mid,
            [
                ("Backing_Voice_1", [(0.0, 0.5, 64, 80)]),
                ("Backing_Voice_2", [(0.0, 0.5, 67, 75)]),
            ],
        )
        self.f0 = _make_f0_curve(1.5)

    def tearDown(self):
        self.tmp.cleanup()

    def test_export_ustx_yaml_schema_pitd_multitrack_and_sustain_alias(self):
        out_path = os.path.join(self.tmp.name, "song.ustx")
        ok = export_ustx("TestSong", out_path, self.main_mid, self.backing_mid, bpm=120.0, f0_curve=self.f0)
        self.assertTrue(ok)
        with open(out_path, encoding="utf-8") as f:
            doc = yaml.safe_load(f)

        self.assertEqual(doc["ustx_version"], "0.7")
        self.assertEqual(doc["resolution"], 480)
        self.assertEqual(doc["bpm"], 120.0)
        # Main_Vocal + 2 backing harmony voices = 3 tracks & 3 voice_parts
        self.assertEqual(len(doc["tracks"]), 3)
        self.assertEqual(len(doc["voice_parts"]), 3)
        # MIDI '-' sustain lyric mapped to OpenUtau '+~'
        main_notes = doc["voice_parts"][0]["notes"]
        self.assertEqual([n["lyric"] for n in main_notes], ["la", "+~"])
        # pitd pitch curve generated from F0Curve on main track
        curves = doc["voice_parts"][0]["curves"]
        self.assertEqual(len(curves), 1)
        self.assertEqual(curves[0]["abbr"], "pitd")
        self.assertGreater(len(curves[0]["xs"]), 10)
        self.assertEqual(len(curves[0]["xs"]), len(curves[0]["ys"]))

    def test_export_svp_json_schema_pitch_delta_and_multitrack(self):
        out_path = os.path.join(self.tmp.name, "song.svp")
        ok = export_svp("TestSong", out_path, self.main_mid, self.backing_mid, bpm=120.0, f0_curve=self.f0, language="ja")
        self.assertTrue(ok)
        with open(out_path, encoding="utf-8") as f:
            doc = json.load(f)

        self.assertEqual(doc["version"], 100)
        self.assertEqual(doc["time"]["tempo"][0]["bpm"], 120.0)
        self.assertEqual(len(doc["tracks"]), 3)
        main_track = doc["tracks"][0]
        self.assertEqual(main_track["mainRef"]["database"]["language"], "japanese")
        # Sustain '-' preserved in SynthV
        self.assertEqual([n["lyrics"] for n in main_track["mainGroup"]["notes"]], ["la", "-"])
        # pitchDelta curve populated with [pos, cents, ...] pairs
        pts = main_track["mainGroup"]["parameters"]["pitchDelta"]["points"]
        self.assertGreater(len(pts), 20)
        self.assertEqual(len(pts) % 2, 0)

    def test_export_vsqx_xml_schema_pit_events_and_safe_hanzi_fallback(self):
        out_path = os.path.join(self.tmp.name, "song.vsqx")
        # Include raw Hanzi without G2P to verify safe default_lyric fallback
        ok = export_vsqx("TestSong", out_path, self.main_mid, bpm=120.0, f0_curve=self.f0, lyrics=["愛", "-"])
        self.assertTrue(ok)
        tree = ET.parse(out_path)
        root = tree.getroot()
        ns = {"v": "http://www.yamaha.co.jp/vocaloid/schema/vsq4/"}

        notes = root.findall(".//v:vsPart/v:note", ns)
        self.assertEqual(len(notes), 2)
        lyrics = [n.find("v:y", ns).text for n in notes]
        self.assertEqual(lyrics, ["a", "-"])

        p_events = [cc for cc in root.findall(".//v:vsPart/v:cc", ns) if cc.find("v:v", ns).attrib.get("id") == "P"]
        self.assertGreater(len(p_events), 10)


if __name__ == "__main__":
    unittest.main()

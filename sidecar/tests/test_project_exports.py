"""The files written besides the stems: DAW projects, the score and the song info."""
import os
import shutil
import tempfile
import unittest

import numpy as np
import pretty_midi
import soundfile as sf

from vopre_sidecar import music_key as mk
from vopre_sidecar import pack_export, reaper_export, song_cache


class ProjectExportTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="vopre_test_")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def test_reaper_splits_multi_voice_harmony_into_tracks(self):
        wav = os.path.join(self.tmp, "01_Instrumental.wav")
        sf.write(wav, np.zeros((44100, 2), dtype=np.float32), 44100, subtype="PCM_16")
        mid = os.path.join(self.tmp, "05_Backing_Vocal.mid")
        pm = pretty_midi.PrettyMIDI(initial_tempo=120.0)
        for idx, pitch in enumerate((64, 67), start=1):
            inst = pretty_midi.Instrument(program=0, name=f"Backing_Voice_{idx}")
            inst.notes.append(pretty_midi.Note(90, pitch, 0.0, 0.5))
            pm.instruments.append(inst)
        pm.write(mid)

        rpp = os.path.join(self.tmp, "song.rpp")
        reaper_export.export_reaper_rpp(
            "Test Song", rpp,
            [("01_Instrumental", wav, "#3B82F6")],
            [("05_Backing_Vocal", mid, "#34D399")],
            bpm=120.0,
        )
        with open(rpp, encoding="utf-8") as f:
            content = f.read()
        self.assertIn('NAME "05_Backing_Vocal_MIDI_1"', content)
        self.assertIn('NAME "05_Backing_Vocal_MIDI_2"', content)
        self.assertEqual(content.count("HASDATA 1 480 QN"), 2)
        self.assertIn("E 0 90 40 5a", content)  # pitch 64 = 0x40, vel 90 = 0x5a
        self.assertIn("E 0 91 43 5a", content)  # channel 1, pitch 67 = 0x43

    def test_exports_write_project_files(self):
        orig_base = song_cache.BASE_OUTPUT_DIR
        song_cache.BASE_OUTPUT_DIR = self.tmp
        try:
            paths = song_cache.SongPaths("Demo")
            os.makedirs(paths.song_dir, exist_ok=True)
            for p in (paths.out_inst, paths.out_main, paths.out_backing):
                sf.write(p, np.zeros((4410, 2), dtype=np.float32), 44100, subtype="PCM_16")
            for p in (paths.main_mid, paths.backing_mid):
                pm = pretty_midi.PrettyMIDI(initial_tempo=120.0)
                inst = pretty_midi.Instrument(program=0, name="Vocal")
                inst.notes.append(pretty_midi.Note(80, 60, 0.0, 0.5))
                pm.instruments.append(inst)
                pm.write(p)

            summary, daw_path = pack_export.write_exports_and_info(
                paths, "Demo", bpm=150.0, bpm_source="bpm.source.detected",
                key_info=mk.KeyInfo(0, True), pad_sec=0.0,
                export_formats=["dawproject", "rpp"], backing_voices_used=2,
            )
            # One summary per language, so the app can follow a language switch.
            self.assertEqual(set(summary), {"zhtw", "zhcn", "en", "ja", "ko"})
            self.assertIn("**Key**: C Major", summary["en"])
            self.assertIn("150 (detected, half-time 75)", summary["en"])
            self.assertIn("自動偵測", summary["zhtw"])
            self.assertIsNotNone(daw_path)
            self.assertTrue(os.path.exists(daw_path))
            self.assertTrue(os.path.exists(os.path.join(paths.song_dir, "Demo.rpp")))
        finally:
            song_cache.BASE_OUTPUT_DIR = orig_base

    def test_projects_without_midi_hold_only_the_stems(self):
        orig_base = song_cache.BASE_OUTPUT_DIR
        song_cache.BASE_OUTPUT_DIR = self.tmp
        try:
            paths = song_cache.SongPaths("NoMidi")
            os.makedirs(paths.song_dir, exist_ok=True)
            for p in (paths.out_inst, paths.out_main, paths.out_backing):
                sf.write(p, np.zeros((4410, 2), dtype=np.float32), 44100, subtype="PCM_16")
            # A MIDI file left from an earlier run must not end up in the project.
            pm = pretty_midi.PrettyMIDI(initial_tempo=120.0)
            inst = pretty_midi.Instrument(program=0, name="Vocal")
            inst.notes.append(pretty_midi.Note(80, 60, 0.0, 0.5))
            pm.instruments.append(inst)
            pm.write(paths.main_mid)

            _, daw_path = pack_export.write_exports_and_info(
                paths, "NoMidi", bpm=None, bpm_source="bpm.source.default",
                key_info=None, pad_sec=0.0,
                export_formats=["dawproject", "rpp", "musicxml"], backing_voices_used=None,
                main_midi=False, backing_midi=False, project_bpm=98.0,
            )
            self.assertTrue(daw_path and os.path.exists(daw_path))
            with open(os.path.join(paths.song_dir, "NoMidi.rpp"), encoding="utf-8") as f:
                rpp = f.read()
            self.assertIn("TEMPO 98.000", rpp)
            self.assertEqual(rpp.count("<TRACK"), 3)
            self.assertNotIn("HASDATA", rpp)
            self.assertFalse(os.path.exists(os.path.join(paths.song_dir, "07_Score_Melody.musicxml")))
        finally:
            song_cache.BASE_OUTPUT_DIR = orig_base

    def test_projects_hold_only_the_midi_made_this_run(self):
        orig_base = song_cache.BASE_OUTPUT_DIR
        song_cache.BASE_OUTPUT_DIR = self.tmp
        try:
            paths = song_cache.SongPaths("Half")
            os.makedirs(paths.song_dir, exist_ok=True)
            for p in (paths.out_inst, paths.out_main, paths.out_backing):
                sf.write(p, np.zeros((4410, 2), dtype=np.float32), 44100, subtype="PCM_16")
            for p in (paths.main_mid, paths.backing_mid):  # main is left from an earlier run
                pm = pretty_midi.PrettyMIDI(initial_tempo=120.0)
                inst = pretty_midi.Instrument(program=0, name="Vocal")
                inst.notes.append(pretty_midi.Note(80, 60, 0.0, 0.5))
                pm.instruments.append(inst)
                pm.write(p)
            seg = (30.0, 60.0, mk.KeyInfo(3, False))
            summary, _ = pack_export.write_exports_and_info(
                paths, "Half", bpm=120.0, bpm_source="bpm.source.detected",
                key_info=mk.KeyInfo(0, True), pad_sec=0.0,
                export_formats=["rpp", "musicxml"], backing_voices_used=1,
                key_segments=[seg], overlap_warnings=["0:10–0:20", ("lyrics.warn.phrase_unaligned", {"n": 2})],
                main_midi=False, backing_midi=True,
            )
            with open(os.path.join(paths.song_dir, "Half.rpp"), encoding="utf-8") as f:
                rpp = f.read()
            self.assertNotIn("04_Main_Vocal", rpp)
            self.assertIn("05_Backing_Vocal", rpp)
            self.assertFalse(os.path.exists(os.path.join(paths.song_dir, "07_Score_Melody.musicxml")))
            # Warnings are written in each summary's own language.
            self.assertIn("0:30–1:00 D# Minor", summary["zhtw"])
            self.assertIn("Phrase 2", summary["en"])
            self.assertIn("第 2 句", summary["zhtw"])
            self.assertIn("0:10–0:20", summary["ja"])
        finally:
            song_cache.BASE_OUTPUT_DIR = orig_base

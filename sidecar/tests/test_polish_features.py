import os
import shutil
import tempfile
import unittest

import numpy as np

try:
    import pretty_midi
    import soundfile as sf

    from vopre_sidecar import beat_grid, pack_export, reaper_export, song_cache
    from vopre_sidecar import midi_transcribe as mt
    from vopre_sidecar import music_key as mk
    from vopre_sidecar import vocal_postproc as vp
    HAS_DEPS = True
except ImportError:
    HAS_DEPS = False


@unittest.skipIf(not HAS_DEPS, "需要安裝好的執行環境")
class PolishFeaturesTest(unittest.TestCase):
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
        self.assertIn('NAME "05_Backing_Vocal_Backing_Voice_1"', content)
        self.assertIn('NAME "05_Backing_Vocal_Backing_Voice_2"', content)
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

    def test_flac_cache_roundtrip(self):
        orig_base, orig_cache = song_cache.BASE_OUTPUT_DIR, song_cache.SONG_CACHE_DIR
        song_cache.BASE_OUTPUT_DIR = self.tmp
        song_cache.SONG_CACHE_DIR = os.path.join(self.tmp, "cache")
        try:
            src_wav = os.path.join(self.tmp, "src.wav")
            t = np.linspace(0, 0.2, 8820, dtype=np.float32)
            audio = np.column_stack([0.3 * np.sin(2 * np.pi * 440 * t), 0.2 * np.sin(2 * np.pi * 660 * t)])
            sf.write(src_wav, audio, 44100, subtype="PCM_24")

            paths = song_cache.SongPaths("FlacSong")
            song_cache.save_cached_audio(src_wav, paths.raw_inst_target)
            self.assertTrue(paths.raw_inst.endswith(".flac"))
            self.assertTrue(os.path.exists(paths.raw_inst))

            # pad_sec=0 converts FLAC -> valid WAV instead of copying FLAC bytes onto .wav
            out_zero = os.path.join(self.tmp, "out_zero.wav")
            beat_grid.write_padded_wav(paths.raw_inst, out_zero, 0.0)
            self.assertEqual(sf.info(out_zero).format, "WAV")
            self.assertEqual(sf.info(out_zero).frames, 8820)

            out_pad = os.path.join(self.tmp, "out_pad.wav")
            beat_grid.write_padded_wav(paths.raw_inst, out_pad, 0.1)
            self.assertEqual(sf.info(out_pad).format, "WAV")
            self.assertEqual(sf.info(out_pad).frames, 8820 + 4410)

        finally:
            song_cache.BASE_OUTPUT_DIR, song_cache.SONG_CACHE_DIR = orig_base, orig_cache

    def test_detected_bpm_rounds_to_the_nearest_integer(self):
        # Detected tempos keep two decimals, not a whole number: rounding drifts the grid on songs
        # that really are not whole-number BPM.
        self.assertEqual(pack_export.resolve_midi_tempo(149.92), (149.92, "bpm.source.detected"))
        self.assertEqual(pack_export.resolve_midi_tempo(87.4512), (87.45, "bpm.source.detected"))
        self.assertEqual(pack_export.resolve_midi_tempo(149.92, 128.5), (128.5, "bpm.source.manual"))
        self.assertEqual(pack_export.resolve_midi_tempo(0), (120.0, "bpm.source.default"))
        self.assertEqual(beat_grid.fmt_bpm(150.0), "150")

    def test_tempo_alt_bpm(self):
        self.assertEqual(beat_grid.tempo_alt_bpm(164.0), ("half", 82.0))
        self.assertEqual(beat_grid.tempo_alt_bpm(72.0), ("double", 144.0))
        self.assertEqual(beat_grid.tempo_alt_bpm(120.0), (None, None))

    def test_key_modulation_detection_and_scale_at_time(self):
        # 12 blocks in C major, followed by 6 blocks modulated +1 semitone to C# major
        c_maj = mk._KEY_TEMPLATES[True][0]
        cs_maj = np.roll(c_maj, 1).tolist()
        blocks = [list(c_maj)] * 12 + [cs_maj] * 6
        global_key = mk.KeyInfo(0, True)

        steady_segs = mk.estimate_key_segments([list(c_maj)] * 18, global_key, block_sec=4.0, pad_sec=1.0)
        self.assertEqual(steady_segs, [])

        mod_segs = mk.estimate_key_segments(blocks, global_key, block_sec=4.0, pad_sec=1.0)
        self.assertEqual(len(mod_segs), 1)
        s, e, k = mod_segs[0]
        self.assertGreaterEqual(s, 45.0)
        self.assertLessEqual(e, 74.0)
        self.assertEqual(k.scale_pitch_classes, mk.KeyInfo(1, True).scale_pitch_classes)

        scale_segs = [(s, e, k.scale_pitch_classes)]
        self.assertEqual(vp.scale_at_time(10.0, global_key.scale_pitch_classes, scale_segs), global_key.scale_pitch_classes)
        self.assertEqual(vp.scale_at_time(60.0, global_key.scale_pitch_classes, scale_segs), k.scale_pitch_classes)

        # Backing out-of-scale weak filter respects modulated segment
        notes = [
            pretty_midi.Note(40, 61, 10.0, 10.15),  # C# weak in C major -> dropped
            pretty_midi.Note(40, 61, 60.0, 60.15),  # C# weak in C# major -> kept
            pretty_midi.Note(95, 60, 10.0, 10.50),  # reference loud note
        ]
        kept = mt._filter_out_of_scale_weak_notes(notes, global_key.scale_pitch_classes, scale_segments=scale_segs)
        self.assertEqual([(n.pitch, n.start) for n in kept], [(61, 60.0), (60, 10.0)])

    def test_three_tier_sep_modes_in_the_catalog(self):
        from vopre_sidecar import config as cfg
        from vopre_sidecar import models

        self.assertEqual(list(cfg.SEP_MODES.keys()), ["fast", "balanced", "quality"])
        self.assertEqual(cfg.SEP_MODES["balanced"]["stage1"], "UVR-MDX-NET-Voc_FT.onnx")
        self.assertEqual(cfg.SEP_MODES["balanced"]["stage2"], "UVR_MDXNET_KARA_2.onnx")

        cat = models.catalog(allow_network=False)
        self.assertEqual(cat["sep_modes"]["balanced"], ["UVR-MDX-NET-Voc_FT.onnx", "UVR_MDXNET_KARA_2.onnx"])
        self.assertIn("UVR-MDX-NET-Voc_FT.onnx", cat["models"])

if __name__ == "__main__":
    unittest.main()

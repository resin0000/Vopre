import os
import re
import shutil
import sys
import tempfile
import unittest
import zipfile

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "src"))

try:
    import pretty_midi
    import soundfile as sf
    import beat_grid
    import i18n
    import midi_transcribe as mt
    import music_key as mk
    import pack_export
    import reaper_export
    import song_cache
    import vocal_postproc as vp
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

    def test_cover_pack_zip_excludes_duplicate_dawproject(self):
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

            _, daw_path = pack_export.write_exports_and_info(
                paths, "Demo", bpm=120.0, bpm_source="自動偵測", bpm_hint="",
                key_info=mk.KeyInfo(0, True), pad_sec=0.0,
                export_formats=["dawproject", "rpp"], backing_voices_used=2,
            )
            self.assertIsNotNone(daw_path)
            self.assertTrue(os.path.exists(daw_path))

            zip_path = pack_export.build_cover_pack_zip(paths, "Demo", export_formats=["dawproject", "rpp"])
            with zipfile.ZipFile(zip_path, "r") as zf:
                names = set(zf.namelist())
            self.assertIn("01_Instrumental.wav", names)
            self.assertIn("Demo.rpp", names)
            self.assertNotIn("Demo.dawproject", names)
        finally:
            song_cache.BASE_OUTPUT_DIR = orig_base

    def test_flac_cache_roundtrip_and_safe_delete(self):
        orig_base = song_cache.BASE_OUTPUT_DIR
        song_cache.BASE_OUTPUT_DIR = self.tmp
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

            self.assertGreater(song_cache.get_song_disk_usage("FlacSong"), 0)
            self.assertFalse(song_cache.delete_cached_song(".."))
            self.assertTrue(song_cache.delete_cached_song("FlacSong"))
            self.assertFalse(os.path.exists(paths.song_dir))
        finally:
            song_cache.BASE_OUTPUT_DIR = orig_base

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

    def test_i18n_covers_app_and_pack_strings(self):
        src_dir = os.path.join(os.path.dirname(__file__), "..", "src")
        missing = []
        pattern = re.compile(r'\btr\(\s*"([^"]+)"')
        for fname in ("app.py", "pack_export.py", "beat_grid.py"):
            with open(os.path.join(src_dir, fname), encoding="utf-8") as f:
                text = f.read()
            for s in pattern.findall(text):
                if s not in i18n._TEXT and s not in ("BPM", "KEY", "PAD"):
                    missing.append((fname, s))
        self.assertEqual(missing, [], f"Missing i18n entries: {missing}")

    def test_three_tier_sep_modes_and_dereverb_resolution(self):
        import config as cfg
        import model_download

        self.assertEqual(list(cfg.SEP_MODES.keys()), ["fast", "balanced", "quality"])
        self.assertEqual(cfg.SEP_MODES["balanced"]["stage1"], "UVR-MDX-NET-Voc_FT.onnx")
        self.assertEqual(cfg.SEP_MODES["balanced"]["stage2"], "UVR_MDXNET_KARA_2.onnx")
        self.assertEqual(cfg.game_size_for_sep_mode("fast"), "small")
        self.assertEqual(cfg.game_size_for_sep_mode("balanced"), "medium")
        self.assertEqual(cfg.game_size_for_sep_mode("quality"), "large")

        with tempfile.TemporaryDirectory() as tmp:
            # No weights installed on disk yet: missing_files('balanced') + paired GAME returns Voc_FT + KARA_2 + game:medium
            orig_dir = model_download.MODEL_DIR
            model_download.MODEL_DIR = tmp
            try:
                self.assertEqual(
                    model_download.missing_files(sep_mode="balanced"),
                    ["UVR-MDX-NET-Voc_FT.onnx", "UVR_MDXNET_KARA_2.onnx"],
                )
                self.assertEqual(
                    model_download.missing_files(
                        sep_mode="balanced",
                        game_size=cfg.game_size_for_sep_mode("balanced"),
                    ),
                    ["UVR-MDX-NET-Voc_FT.onnx", "UVR_MDXNET_KARA_2.onnx", "game:medium"],
                )
            finally:
                model_download.MODEL_DIR = orig_dir

            # Under DirectML without existing .pth, resolve_dereverb_model picks FoxJoy ONNX
            orig_prof = cfg.DEVICE_PROFILE
            cfg.DEVICE_PROFILE = type(orig_prof)(
                backend="dml", adapter_index=0, adapter_name="AMD",
                dedicated_vram_bytes=8 << 30, supports_torch_gpu=False, supports_onnx_gpu=True,
            )
            try:
                self.assertEqual(cfg.resolve_dereverb_model(tmp), cfg.DEREVERB_ONNX_MODEL_NAME)
            finally:
                cfg.DEVICE_PROFILE = orig_prof


if __name__ == "__main__":
    unittest.main()

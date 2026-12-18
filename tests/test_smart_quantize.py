"""智慧節奏量化模組單元測試（smart_quantize + vocal_postproc 整合）。"""
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "src"))

from smart_quantize import (
    metric_level,
    quantize_notes_smart,
    smart_quantize_musical,
)
from vocal_postproc import (
    QuantizeConfig,
    normalize_quantize_mode,
    strength_to_simplicity,
    validate_quantize_config,
)


class SmartQuantizeTests(unittest.TestCase):
    def test_snaps_slightly_human_notes_to_beats_and_preserves_rests(self):
        # 120 BPM -> 1 beat = 0.5s, 1/16 = 0.125s
        notes = [
            (0.02, 0.48, 60.0),   # near beat 0 -> beat 1
            (0.51, 0.99, 62.0),   # near beat 1 -> beat 2
            (1.52, 1.98, 64.0),   # 1-beat rest between 1.0 and 1.5
            (2.01, 2.49, 65.0),
        ]
        out = quantize_notes_smart(notes, bpm=120.0, simplicity=2.5, grid_div=4)
        self.assertEqual(len(out), len(notes))
        # Snapped very close to exact quarter beats
        self.assertAlmostEqual(out[0][0], 0.0, places=2)
        self.assertAlmostEqual(out[1][0], 0.5, places=2)
        self.assertAlmostEqual(out[2][0], 1.5, places=2)
        # Rest between note 1 and note 2 preserved (~0.5s)
        self.assertGreaterEqual(out[2][0] - out[1][1], 0.35)
        # Pitches strictly preserved
        self.assertEqual([n[2] for n in out], [60.0, 62.0, 64.0, 65.0])

    def test_zero_overlap_and_positive_duration_invariant(self):
        # Include slightly overlapping raw notes from transcription jitter
        notes = [
            (0.01, 0.27, 60.0),
            (0.25, 0.52, 62.0),   # 20ms overlap with previous
            (0.51, 0.76, 64.0),   # 10ms overlap with previous
            (0.76, 1.02, 67.0),
        ]
        out = quantize_notes_smart(notes, bpm=120.0, simplicity=2.0, grid_div=4)
        self.assertEqual(len(out), len(notes))
        for i, (s, e, _p) in enumerate(out):
            self.assertGreaterEqual(s, 0.0)
            self.assertLess(s, e)
            if i + 1 < len(out):
                self.assertLessEqual(e, out[i + 1][0] + 1e-9)

    def test_auto_refinement_preserves_short_grace_notes(self):
        # At 120 BPM: 1/16 = 0.125s, 1/32 = 0.0625s, 1/64 = 0.03125s
        notes = [
            (0.00, 0.055, 60.0),   # ~1/32 grace note
            (0.06, 0.50, 62.0),    # landing note
            (0.50, 0.535, 64.0),   # ~1/64 very fast ornament
            (0.54, 1.00, 65.0),
        ]
        out = quantize_notes_smart(notes, bpm=120.0, simplicity=3.0, grid_div=4)
        self.assertEqual(len(out), 4)
        for i, (s, e, _p) in enumerate(out):
            self.assertGreater(e - s, 0.01)
            if i + 1 < len(out):
                self.assertLessEqual(e, out[i + 1][0] + 1e-9)
        # Grace notes stay short (at most a 1/16th note = 0.125s, never blown up to an 8th/quarter)
        self.assertLessEqual(out[0][1] - out[0][0], 0.13)
        self.assertLessEqual(out[2][1] - out[2][0], 0.13)

    def test_phrase_splitting_on_two_beat_rest_keeps_phrases_independent(self):
        # Phrase 1 at 0..1s, Phrase 2 starts after 4 beats (2.0s) rest at 3.0s
        notes = [
            (0.01, 0.49, 60.0),
            (0.51, 0.99, 62.0),
            (3.02, 3.48, 67.0),
            (3.51, 3.99, 69.0),
        ]
        out = quantize_notes_smart(notes, bpm=120.0, simplicity=2.5, phrase_gap_beats=2.0)
        self.assertEqual(len(out), 4)
        self.assertAlmostEqual(out[0][0], 0.0, places=2)
        self.assertAlmostEqual(out[2][0], 3.0, places=2)
        # Large gap between phrases preserved (~2.0s)
        self.assertGreater(out[2][0] - out[1][1], 1.8)

    def test_empty_and_invalid_bpm_passthrough(self):
        self.assertEqual(quantize_notes_smart([], bpm=120.0), [])
        raw = [(0.13, 0.47, 60.0)]
        self.assertEqual(quantize_notes_smart(raw, bpm=0.0), raw)
        self.assertEqual(quantize_notes_smart(raw, bpm=-10.0), raw)

    def test_smart_quantize_musical_480_ppq_roundtrip(self):
        # Contiguous notes slightly off 480 PPQ beats snap cleanly to exact beats
        res = smart_quantize_musical([(0, 470), (470, 955)], simplicity=2.5, ticks_per_quarter=480)
        self.assertTrue(res.ok)
        self.assertEqual(res.notes, [(0, 480), (480, 960)])
        self.assertEqual(metric_level(0), "beat")

    def test_quantize_config_validation_and_simplicity_mapping(self):
        self.assertEqual(normalize_quantize_mode("SMART"), "smart")
        self.assertEqual(normalize_quantize_mode("soft"), "soft")
        self.assertEqual(normalize_quantize_mode("invalid"), "smart")
        self.assertEqual(normalize_quantize_mode(""), "off")

        self.assertAlmostEqual(strength_to_simplicity(0.0), 0.5, places=5)
        self.assertAlmostEqual(strength_to_simplicity(0.8), 4.0, places=5)

        cfg_off = validate_quantize_config("smart", 0.0)
        self.assertEqual(cfg_off.quantize_mode, "off")
        cfg_smart = validate_quantize_config("smart", 0.4)
        self.assertEqual(cfg_smart, QuantizeConfig("smart", 0.4, 4))

    def test_key_snap_preserves_well_sung_accidentals(self):
        from vocal_postproc import _snap_pitch_to_scale
        a_major = {9, 11, 1, 2, 4, 6, 8}  # G4 (67) and D#5 (75) are out-of-scale accidentals
        self.assertEqual(_snap_pitch_to_scale(67.05, a_major), 67.0)
        self.assertEqual(_snap_pitch_to_scale(66.92, a_major), 67.0)
        self.assertEqual(_snap_pitch_to_scale(74.85, a_major), 75.0)
        self.assertEqual(_snap_pitch_to_scale(66.45, a_major), 66.0)
        self.assertEqual(_snap_pitch_to_scale(67.45, a_major), 68.0)


if __name__ == "__main__":
    unittest.main()

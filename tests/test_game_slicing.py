"""GAME ONNX 切片合併與批次推論單元測試。"""
import os
import sys
import unittest
from unittest.mock import patch

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "src"))

from game_engine import GameExtractor, _slice_waveform


def _make_tone(sr, sec, freq=440.0, amp=0.3):
    t = np.arange(int(round(sr * sec)), dtype=np.float32) / sr
    return (amp * np.sin(2.0 * np.pi * freq * t)).astype(np.float32)


def _place_tone(y, sr, start_sec, dur_sec, freq=440.0, amp=0.3):
    s = int(round(start_sec * sr))
    tone = _make_tone(sr, dur_sec, freq=freq, amp=amp)
    e = min(len(y), s + len(tone))
    y[s:e] = tone[: e - s]


class GameSlicingTests(unittest.TestCase):
    def test_tiny_tail_fragment_is_merged_not_dropped(self):
        sr = 16000
        y = np.zeros(int(10.0 * sr), dtype=np.float32)
        _place_tone(y, sr, 0.5, 6.0)       # main phrase 0.5..6.5s
        _place_tone(y, sr, 7.2, 0.15)      # tiny 0.15s (< 0.35s) tail pickup

        slices = _slice_waveform(y, sr, max_sec=15.0, min_sec=5.0, tiny_sec=0.35)
        self.assertGreaterEqual(len(slices), 1)
        # The tiny 7.2..7.35s vocal event MUST be covered by a slice
        covered = any(s <= int(7.2 * sr) and e >= int(7.32 * sr) for s, e in slices)
        self.assertTrue(covered, f"Tiny tail segment dropped: {slices}")
        # Merged into the preceding chunk rather than left as a < 0.35s fragment
        for s, e in slices:
            self.assertGreaterEqual((e - s) / sr, 0.35)

    def test_tiny_head_and_middle_fragments_merge_preserving_timeline(self):
        sr = 16000
        y = np.zeros(int(18.0 * sr), dtype=np.float32)
        _place_tone(y, sr, 0.2, 0.12)      # tiny head pickup
        _place_tone(y, sr, 1.0, 5.5)       # phrase 1 (1.0..6.5s)
        _place_tone(y, sr, 7.1, 0.15)      # tiny middle interjection
        _place_tone(y, sr, 8.2, 6.0)       # phrase 2 (8.2..14.2s)

        slices = _slice_waveform(y, sr, max_sec=15.0, min_sec=5.0, tiny_sec=0.35)
        self.assertGreaterEqual(len(slices), 1)
        # All 4 vocal events must remain inside the sliced ranges in order
        for t_check in (0.25, 3.0, 7.15, 11.0):
            idx = int(t_check * sr)
            self.assertTrue(any(s <= idx <= e for s, e in slices), f"Missing event at {t_check}s in {slices}")
        # Slices are strictly ordered and non-overlapping
        for (s1, e1), (s2, e2) in zip(slices, slices[1:]):
            self.assertLessEqual(e1, s2)
            self.assertLess(s1, e1)
            self.assertLess(s2, e2)

    def test_long_continuous_vocal_splits_into_5_to_15s_bounds(self):
        sr = 16000
        # 36 seconds of continuous vocal with mild dips every 9 seconds
        y = _make_tone(sr, 36.0, amp=0.35)
        for dip_t in (9.0, 18.0, 27.0):
            s = int((dip_t - 0.1) * sr)
            e = int((dip_t + 0.1) * sr)
            y[s:e] *= 0.05

        slices = _slice_waveform(y, sr, max_sec=15.0, min_sec=5.0, tiny_sec=0.35)
        self.assertGreaterEqual(len(slices), 3)
        for s, e in slices:
            dur = (e - s) / sr
            self.assertLessEqual(dur, 15.5)
            self.assertGreaterEqual(dur, 4.0)

    def test_isolated_tiny_clip_is_kept_and_padded_safely(self):
        sr = 16000
        # Entire clip is only 0.10s (1600 samples < 2048)
        y = _make_tone(sr, 0.10, amp=0.3)
        slices = _slice_waveform(y, sr, max_sec=15.0, min_sec=5.0, tiny_sec=0.35)
        self.assertEqual(len(slices), 1)
        self.assertEqual(slices[0][0], 0)
        self.assertEqual(slices[0][1], len(y))

    def test_length_bucketed_infer_batch_preserves_timeline_order(self):
        # Mock a GameExtractor without loading real ONNX files
        ext = GameExtractor.__new__(GameExtractor)
        ext.sr = 16000
        ext.batch_size = 2

        called_batch_lengths = []

        def fake_infer_batch(waveforms):
            called_batch_lengths.append([len(w) for w in waveforms])
            out = []
            for w in waveforms:
                dur = len(w) / ext.sr
                out.append((
                    np.array([60.0 + round(dur)], dtype=np.float32),
                    np.array([min(0.5, dur)], dtype=np.float32),
                    np.array([True], dtype=bool),
                ))
            return out

        ext.infer_batch = fake_infer_batch

        # 4 slices of mixed durations: 12s, 4s, 11s, 3.5s
        sr = 16000
        y = np.zeros(int(40.0 * sr), dtype=np.float32)
        fake_slices = [
            (0, int(12.0 * sr)),
            (int(13.0 * sr), int(17.0 * sr)),
            (int(18.0 * sr), int(29.0 * sr)),
            (int(30.0 * sr), int(33.5 * sr)),
        ]
        with patch("game_engine.librosa.load", return_value=(y, sr)), \
             patch("game_engine._slice_waveform", return_value=fake_slices):
            notes = ext.extract("dummy.wav")

        # Bucketing sorted lengths [3.5, 4.0] and [11.0, 12.0] into two batches
        self.assertEqual(len(called_batch_lengths), 2)
        self.assertLessEqual(max(called_batch_lengths[0]), int(4.1 * sr))
        self.assertGreaterEqual(min(called_batch_lengths[1]), int(10.9 * sr))
        # Returned notes MUST be restored to original chronological order
        starts = [n[0] for n in notes]
        self.assertEqual(starts, [0.0, 13.0, 18.0, 30.0])


if __name__ == "__main__":
    unittest.main()

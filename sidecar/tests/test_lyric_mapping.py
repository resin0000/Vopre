"""GAME-first 單調 DP 歌詞對齊與同音切分單元測試。"""
import os
import tempfile
import unittest
import xml.etree.ElementTree as ET

import pretty_midi

from vopre_sidecar.lyric_mapping import (
    SUSTAIN_LYRIC,
    LyricOptions,
    LyricUnit,
    MappingStats,
    build_lyric_units,
    map_lyrics_to_notes,
)
from vopre_sidecar.lyric_pipeline import align_and_map_lyrics
from vopre_sidecar.midi_transcribe import _write_midi
from vopre_sidecar.musicxml_export import export_musicxml
from vopre_sidecar.vocal_postproc import VocalNote


class LyricMappingTests(unittest.TestCase):
    def test_one_to_one_alignment_and_pitch_preservation(self):
        notes = [
            VocalNote(0.50, 0.90, 60, 100),
            VocalNote(0.95, 1.35, 62, 95),
            VocalNote(1.40, 1.85, 64, 90),
        ]
        units = [
            LyricUnit(0.52, 0.90, "き", group=0),
            LyricUnit(0.96, 1.35, "み", group=1),
            LyricUnit(1.41, 1.85, "を", group=2),
        ]
        stats = MappingStats()
        out = map_lyrics_to_notes(notes, units, stats=stats)
        self.assertEqual(len(out), 3)
        self.assertEqual([n.lyric for n in out], ["き", "み", "を"])
        self.assertEqual([n.pitch for n in out], [60, 62, 64])
        self.assertEqual([n.velocity for n in out], [100, 95, 90])
        self.assertEqual(stats.matched, 3)

    def test_legato_same_pitch_note_splits_at_vowel_nucleus(self):
        # GAME merged two syllables "a" and "i" sung legato on C4 into one 1.0s note
        notes = [VocalNote(1.00, 2.00, 60, 110)]
        units = [
            LyricUnit(1.02, 1.48, "あ", group=0),
            LyricUnit(1.48, 1.98, "い", group=1),
        ]
        stats = MappingStats()
        out = map_lyrics_to_notes(notes, units, stats=stats)
        self.assertEqual(len(out), 2)
        self.assertEqual(stats.splits, 1)
        self.assertEqual([n.lyric for n in out], ["あ", "い"])
        self.assertEqual([n.pitch for n in out], [60, 60])
        self.assertEqual([n.velocity for n in out], [110, 110])
        self.assertAlmostEqual(out[0].start, 1.00, places=3)
        self.assertAlmostEqual(out[0].end, 1.48, places=3)
        self.assertAlmostEqual(out[1].start, 1.48, places=3)
        self.assertAlmostEqual(out[1].end, 2.00, places=3)

    def test_unmatchable_syllable_drops_without_shifting_later_lyrics(self):
        # An extra ghost syllable at 1.1s between distant notes must drop rather than shift "さ" onto the 3.0s note
        notes = [
            VocalNote(0.50, 0.90, 60, 100),
            VocalNote(3.00, 3.50, 64, 100),
        ]
        units = [
            LyricUnit(0.51, 0.90, "あ", group=0),
            LyricUnit(1.20, 1.50, "phantom", group=1),
            LyricUnit(3.02, 3.48, "さ", group=2),
        ]
        stats = MappingStats()
        out = map_lyrics_to_notes(notes, units, stats=stats)
        self.assertEqual([n.lyric for n in out], ["あ", "さ"])
        self.assertIn("phantom", stats.dropped)

    def test_melisma_gets_dash_and_distant_hum_stays_unlabeled(self):
        notes = [
            VocalNote(0.50, 0.80, 60, 100),   # syllable "La"
            VocalNote(0.80, 1.15, 62, 95),    # pitch change inside "La" span -> melisma '-'
            VocalNote(3.50, 4.00, 65, 80),    # isolated hum well after any syllable -> ""
        ]
        units = [LyricUnit(0.50, 1.18, "La", group=0)]
        out = map_lyrics_to_notes(notes, units)
        self.assertEqual([n.lyric for n in out], ["La", SUSTAIN_LYRIC, ""])

    def test_lyric_options_disabled_by_default_and_mode_resolution(self):
        opts = LyricOptions()
        self.assertFalse(opts.enabled)
        self.assertEqual(opts.resolved_output_mode(), "kana")
        self.assertEqual(LyricOptions(enabled=True, language="zh", output_mode="auto").resolved_output_mode(), "hanzi")
        self.assertEqual(LyricOptions(enabled=True, language="zh", output_mode="pinyin").resolved_output_mode(), "pinyin")

    def test_disabled_pipeline_bypasses_zero_overhead(self):
        notes = [VocalNote(0.5, 1.0, 60, 100)]
        out, warnings = align_and_map_lyrics("nonexistent.wav", notes, LyricOptions(enabled=False), "nonexistent_dir")
        self.assertEqual(warnings, [])
        self.assertEqual(out, notes)

    def test_utf8_smf_lyric_roundtrip_across_mid_and_musicxml(self):
        with tempfile.TemporaryDirectory() as tmp:
            mid_p = os.path.join(tmp, "04_Main_Vocal.mid")
            xml_p = os.path.join(tmp, "out.musicxml")

            inst = pretty_midi.Instrument(program=0, name="Main_Vocal")
            inst.notes.append(pretty_midi.Note(100, 60, 0.5, 1.0))
            inst.notes.append(pretty_midi.Note(95, 62, 1.0, 1.5))
            _write_midi([inst], mid_p, 120.0, lyrics=[(0.5, "君"), (1.0, "-")])

            self.assertTrue(export_musicxml("Song", xml_p, mid_p, bpm=120.0))

            tree = ET.parse(xml_p)
            lyric_texts = [el.text for el in tree.findall(".//lyric/text")]
            self.assertEqual(lyric_texts, ["君", "-"])

    def test_japanese_sokuon_does_not_shift_kana_lyrics(self):
        from vopre_sidecar.lyric_vendor.HubertFA.tools.align_word import Phoneme, Word

        def _word(start, end, text, phones):
            w = Word(start, end, text)
            dur = (end - start) / len(phones)
            for idx, p in enumerate(phones):
                w.append_phoneme(Phoneme(start + idx * dur, start + (idx + 1) * dur, p))
            return w

        # With cl present as an unvoiced word from TiFA
        aligned_with_cl = [
            _word(0.0, 0.3, "ki", ["k", "i"]),
            _word(0.3, 0.4, "cl", ["cl"]),
            _word(0.4, 0.7, "to", ["t", "o"]),
            _word(0.7, 1.0, "ne", ["n", "e"]),
        ]
        # And with cl omitted from the word list altogether
        aligned_without_cl = [aligned_with_cl[0], aligned_with_cl[2], aligned_with_cl[3]]

        for aligned in (aligned_with_cl, aligned_without_cl):
            for display in (["き", "っ", "と", "ね"], ["キ", "ッ", "ト", "ネ"]):
                units = build_lyric_units(aligned, display, language="ja")
                expected = ["き", "と", "ね"] if display[0] == "き" else ["キ", "ト", "ネ"]
                self.assertEqual([u.lyric for u in units], expected)

    def test_align_chunks_unmatched_phrase_still_converts_asr_to_kana(self):
        from unittest.mock import patch

        import numpy as np

        from vopre_sidecar.lyric_pipeline import _align_chunks
        from vopre_sidecar.lyric_vendor.HubertFA.tools.align_word import Phoneme, Word

        def _word(start, end, text, phones):
            w = Word(start, end, text)
            dur = (end - start) / len(phones)
            for idx, p in enumerate(phones):
                w.append_phoneme(Phoneme(start + idx * dur, start + (idx + 1) * dur, p))
            return w

        class _FakeAsr:
            def transcribe(self, wavs, batch_size=4):
                # chunk 0 matches reference "きっとね"; chunk 1 does not match reference
                return [
                    {"phonemes": ["k", "i", "cl", "t", "o", "n", "e"]},
                    {"phonemes": ["a", "cl", "s", "o", "b", "u"]},
                ]

        fake_aligned = {
            "chunk_0": ("", 1.0, [
                _word(0.0, 0.3, "ki", ["k", "i"]),
                _word(0.3, 0.4, "cl", ["cl"]),
                _word(0.4, 0.7, "to", ["t", "o"]),
                _word(0.7, 1.0, "ne", ["n", "e"]),
            ]),
            "chunk_1": ("", 1.0, [
                _word(0.0, 0.3, "a", ["a"]),
                _word(0.3, 0.4, "cl", ["cl"]),
                _word(0.4, 0.7, "so", ["s", "o"]),
                _word(0.7, 1.0, "bu", ["b", "u"]),
            ]),
        }
        fake_display = {
            "chunk_0": [("ki", ""), ("cl", ""), ("to", ""), ("ne", "")],
            "chunk_1": [("a", ""), ("cl", ""), ("so", ""), ("bu", "")],
        }
        chunks = [
            (0.0, 1.0, [VocalNote(0.15, 0.30, 60), VocalNote(0.55, 0.70, 62), VocalNote(0.85, 1.00, 64)]),
            (2.0, 3.0, [VocalNote(2.05, 2.30, 65), VocalNote(2.55, 2.70, 67), VocalNote(2.85, 3.00, 69)]),
        ]
        opts = LyricOptions(enabled=True, language="ja", output_mode="kana", reference_lyrics="きっとね")
        with (
            tempfile.TemporaryDirectory() as tmp,
            patch("vopre_sidecar.lyric_pipeline._get_asr", return_value=_FakeAsr()),
            patch("vopre_sidecar.lyric_pipeline._get_tifa_model", return_value=object()),
            patch("vopre_sidecar.lyric_vendor.TiFA.aligner.run_tifa_fa", return_value=(fake_aligned, fake_display)),
        ):
            mapped, warnings = _align_chunks(
                np.zeros(48000, dtype=np.float32), chunks, "ja", opts, tmp, tmp, use_gpu=False
            )
        self.assertEqual([n.lyric for n in mapped], ["き", "と", "ね", "あ", "そ", "ぶ"])
        self.assertEqual(warnings, [])

    def test_tifa_pt_to_onnx_exporter_imports(self):
        from vopre_sidecar.lyric_vendor.TiFA.torch_export import export_tifa_pt_to_onnx

        self.assertTrue(callable(export_tifa_pt_to_onnx))



if __name__ == "__main__":
    unittest.main()

"""GAME-first 單調 DP 歌詞對齊與同音切分單元測試。"""
import os
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET

import pretty_midi
import yaml

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "src"))

from lyric_mapping import (
    SUSTAIN_LYRIC,
    LyricOptions,
    LyricUnit,
    MappingStats,
    map_lyrics_to_notes,
)
from lyric_pipeline import align_and_map_lyrics
from midi_transcribe import _write_midi
import model_download
from musicxml_export import export_musicxml
from synth_export import export_svp, export_ustx
from vocal_postproc import VocalNote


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

    def test_utf8_smf_lyric_roundtrip_across_mid_ustx_svp_musicxml(self):
        with tempfile.TemporaryDirectory() as tmp:
            mid_p = os.path.join(tmp, "04_Main_Vocal.mid")
            ustx_p = os.path.join(tmp, "out.ustx")
            svp_p = os.path.join(tmp, "out.svp")
            xml_p = os.path.join(tmp, "out.musicxml")

            inst = pretty_midi.Instrument(program=0, name="Main_Vocal")
            inst.notes.append(pretty_midi.Note(100, 60, 0.5, 1.0))
            inst.notes.append(pretty_midi.Note(95, 62, 1.0, 1.5))
            _write_midi([inst], mid_p, 120.0, lyrics=[(0.5, "君"), (1.0, "-")])

            self.assertTrue(export_ustx("Song", ustx_p, mid_p, None, bpm=120.0))
            self.assertTrue(export_svp("Song", svp_p, mid_p, None, bpm=120.0, language="ja"))
            self.assertTrue(export_musicxml("Song", xml_p, mid_p, bpm=120.0))

            with open(ustx_p, encoding="utf-8") as f:
                u = yaml.safe_load(f)
            self.assertEqual([n["lyric"] for n in u["voice_parts"][0]["notes"]], ["君", "+~"])

            import json
            with open(svp_p, encoding="utf-8") as f:
                s = json.load(f)
            self.assertEqual([n["lyrics"] for n in s["tracks"][0]["mainGroup"]["notes"]], ["君", "-"])

            tree = ET.parse(xml_p)
            lyric_texts = [el.text for el in tree.findall(".//lyric/text")]
            self.assertEqual(lyric_texts, ["君", "-"])

    def test_model_download_missing_files_for_lyrics(self):
        with tempfile.TemporaryDirectory() as tmp:
            orig_dir = model_download.MODEL_DIR
            model_download.MODEL_DIR = tmp
            try:
                zh_missing = model_download.missing_files(lyric_lang="zh")
                ja_missing = model_download.missing_files(lyric_lang="ja")
                self.assertEqual(zh_missing, ["lyric:pinyin_asr", "lyric:tifa"])
                self.assertEqual(ja_missing, ["lyric:romaji_asr", "lyric:kashi_g2p", "lyric:tifa"])
                self.assertGreater(int(model_download.format_size(zh_missing).split()[0]), 200)
            finally:
                model_download.MODEL_DIR = orig_dir

    def test_tifa_archive_pt_fallback_detection(self):
        from lyric_vendor.TiFA.torch_export import export_tifa_pt_to_onnx

        self.assertTrue(callable(export_tifa_pt_to_onnx))
        spec = model_download._LYRIC_ARCHIVE_SPECS["lyric:tifa"]
        with tempfile.TemporaryDirectory() as tmp:
            pt_dir = os.path.join(tmp, "TIFA-1.0")
            os.makedirs(pt_dir, exist_ok=True)
            for fn in ("config.yaml", "vocabulary.json", "model.pt"):
                open(os.path.join(pt_dir, fn), "wb").close()
            found, needs_export = model_download._find_extracted_lyric_dir(tmp, spec)
            self.assertEqual(found, pt_dir)
            self.assertTrue(needs_export)

    def test_japanese_processor_accepts_lyric_pipeline_kwargs(self):
        from lyric_vendor.LyricFA.tools.lyric_matcher import LyricMatcher

        matcher = LyricMatcher("ja", engine="kana", model_dir=None)
        data = matcher.process_lyric_text("あいうえお")
        self.assertGreaterEqual(len(data.text_list), 1)


if __name__ == "__main__":
    unittest.main()

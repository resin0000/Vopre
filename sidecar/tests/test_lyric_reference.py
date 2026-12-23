"""參考歌詞：拼音／假名轉換與 ASR 片段比對。"""
import tempfile
import unittest
from pathlib import Path

from vopre_sidecar.lyric_reference import ReferenceLyrics, build_reference, format_romanization, match_asr
from vopre_sidecar.pack_export import export_lyrics_txt


def _ref(*pairs):
    return ReferenceLyrics(tuple(d for d, _ in pairs), tuple(p for _, p in pairs))


class MandarinReferenceTests(unittest.TestCase):
    def test_traditional_characters_are_kept_for_display(self):
        ref = build_reference("我們 你說的話", "zh")
        self.assertEqual(ref.display, ("我", "們", "你", "說", "的", "話"))
        self.assertEqual(ref.phonetic, ("wo", "men", "ni", "shuo", "de", "hua"))

    def test_polyphones_use_phrases_even_in_traditional(self):
        # 「髮」簡化後是多音字「发」，要靠「头发」這個詞組才讀 fa；「長大」的「長」讀 zhang
        self.assertEqual(build_reference("頭髮", "zh").phonetic, ("tou", "fa"))
        self.assertEqual(build_reference("長大", "zh").phonetic, ("zhang", "da"))

    def test_punctuation_latin_and_digits_are_dropped(self):
        ref = build_reference("愛你，baby 1 次！", "zh")
        self.assertEqual(ref.display, ("愛", "你", "次"))

    def test_empty_text(self):
        self.assertEqual(build_reference("  ", "zh"), ReferenceLyrics((), ()))


class JapaneseReferenceTests(unittest.TestCase):
    def test_kana_and_romaji_stay_index_aligned(self):
        ref = build_reference("きょうはいい", "ja")
        self.assertEqual(ref.display, ("きょ", "う", "は", "い", "い"))
        self.assertEqual(ref.phonetic, ("kyo", "u", "ha", "i", "i"))

    def test_digits_never_reach_the_aligner(self):
        # One digit among the syllables makes TiFA reject the whole phrase ("Unknown phonemes ['1']").
        for text in ("叩き込む1人", "叩き込む１人", "100回"):
            ref = build_reference(text, "ja")
            self.assertFalse([p for p in ref.phonetic if any(c.isdigit() for c in p)], text)
            self.assertEqual(len(ref.display), len(ref.phonetic), text)
            self.assertTrue(ref.phonetic, text)

    def test_kanji_zero_never_reaches_the_aligner(self):
        # "〇" is not str.isdigit(), but the G2P passes it through unread just like "1".
        ref = build_reference("〇いい", "ja")
        self.assertEqual(ref.display, ("い", "い"))
        self.assertEqual(ref.phonetic, ("i", "i"))


class MatchAsrTests(unittest.TestCase):
    REF = _ref(("我", "wo"), ("們", "men"), ("一", "yi"), ("起", "qi"), ("去", "qu"), ("看", "kan"),
               ("海", "hai"), ("你", "ni"), ("說", "shuo"), ("的", "de"), ("話", "hua"))

    def test_exact_substring(self):
        m = match_asr("ni shuo de hua".split(), self.REF)
        self.assertEqual(m.display, ["你", "說", "的", "話"])
        self.assertEqual(m.phonetic, ["ni", "shuo", "de", "hua"])

    def test_misheard_syllable_takes_the_reference(self):
        m = match_asr("ni shou de hua".split(), self.REF)
        self.assertEqual(m.display, ["你", "說", "的", "話"])

    def test_extra_asr_syllable_is_dropped(self):
        m = match_asr("qu kan a hai".split(), self.REF)
        self.assertEqual(m.display, ["去", "看", "海"])

    def test_syllable_the_asr_missed_is_not_inserted(self):
        m = match_asr("yi qu kan".split(), self.REF)
        self.assertEqual(m.display, ["一", "去", "看"])

    def test_unrelated_audio_returns_none(self):
        self.assertIsNone(match_asr("a b c d".split(), self.REF))
        self.assertIsNone(match_asr([], self.REF))
        self.assertIsNone(match_asr(["wo"], ReferenceLyrics((), ())))

    def test_repeated_chorus_picks_the_first_occurrence(self):
        ref = _ref(("啦", "la"), ("愛", "ai"), ("你", "ni"), ("嗎", "ma"), ("愛", "ai"), ("你", "ni"))
        m = match_asr(["ai", "ni"], ref)
        self.assertEqual(m.display, ["愛", "你"])
        self.assertEqual(match_asr(["ma", "ai", "ni"], ref).display, ["嗎", "愛", "你"])


class WordRomanizationTests(unittest.TestCase):
    def test_japanese_words_and_conjugations_are_grouped(self):
        self.assertEqual(
            format_romanization("心のままに 貪るお互い", "ja"),
            "kokoro no mama ni musaboru otagai",
        )
        self.assertEqual(
            format_romanization("有り？有り？有り？", "ja"),
            "ari ari ari",
        )

    def test_sokuon_and_long_vowel_avoid_cl_marker(self):
        out = format_romanization("恋愛とラーメンと走った夜", "ja")
        self.assertNotIn("cl", out.split())
        self.assertEqual(out, "ren'ai to raamen to hashitta yoru")

    def test_particles_wa_and_e_in_context(self):
        self.assertEqual(
            format_romanization("私はあなたへ走る", "ja"),
            "watashi wa anata e hashiru",
        )

    def test_chinese_export_keeps_syllables_and_english_casing(self):
        self.assertEqual(format_romanization("我們 說的話", "zh"), "wo men shuo de hua")
        self.assertEqual(format_romanization("愛你，Make It！", "zh"), "ai ni Make It")
        self.assertEqual(format_romanization("頭髮長大了 Don't cry", "zh"), "tou fa zhang da le Don't cry")

    def test_japanese_preserves_english_and_contractions(self):
        self.assertEqual(
            format_romanization("Make It すべき Make It すべき", "ja"),
            "Make It subeki Make It subeki",
        )
        self.assertEqual(
            format_romanization("Don't stop 走る", "ja"),
            "Don't stop hashiru",
        )

    def test_export_lyrics_txt_uses_word_romaji(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "08_Lyrics.txt"
            ok = export_lyrics_txt(str(p), "心のままに 貪るお互い\n", language="ja", include_romanization=True)
            self.assertTrue(ok)
            content = p.read_text(encoding="utf-8").splitlines()
            self.assertEqual(content, ["心のままに 貪るお互い", "kokoro no mama ni musaboru otagai"])


if __name__ == "__main__":
    unittest.main()

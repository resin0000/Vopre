"""參考歌詞：拼音／假名轉換與 ASR 片段比對。"""
import unittest

from vopre_sidecar.lyric_reference import ReferenceLyrics, build_reference, match_asr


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


if __name__ == "__main__":
    unittest.main()

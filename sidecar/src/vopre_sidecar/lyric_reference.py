"""參考歌詞：拆成音節、轉成 ASR 用的拼寫，並找出每段 ASR 結果對應到哪幾個字。

- 中文：每個漢字一個音節，比對用不帶聲調的拼音；顯示保留使用者原本的字（繁體就是繁體）。
  簡體只在查拼音字典時於內部使用。
- 日文：每個音拍一個音節，比對用羅馬字，顯示用假名。
"""
from __future__ import annotations

import re
import threading
from dataclasses import dataclass

MIN_MATCH_RATIO = 0.3  # ASR 音節至少要有這個比例和參考歌詞完全相同，才採用參考歌詞

_ENGINE_LOCK = threading.Lock()
_PINYIN_ENGINE = None


@dataclass(frozen=True)
class ReferenceLyrics:
    """逐音節的參考歌詞；display 和 phonetic 一一對應、長度相同。"""
    display: tuple[str, ...]
    phonetic: tuple[str, ...]


@dataclass(frozen=True)
class ReferenceMatch:
    """一段 ASR 結果在參考歌詞裡對到的音節（順序與 ASR 相同）。"""
    display: list[str]
    phonetic: list[str]


def build_reference(text: str, language: str, kashi_model_dir: str | None = None) -> ReferenceLyrics:
    text = re.sub(r"\s+", " ", str(text or "")).strip()
    if not text:
        return ReferenceLyrics((), ())
    if language == "zh":
        return _build_mandarin(text)
    return _build_japanese(text, kashi_model_dir)


def _pinyin_engine():
    global _PINYIN_ENGINE
    with _ENGINE_LOCK:
        if _PINYIN_ENGINE is None:
            from .lyric_vendor.TiFA.g2p.converters.cpp_pinyin import PinyinEngine

            _PINYIN_ENGINE = PinyinEngine()
        return _PINYIN_ENGINE


def _is_cjk(ch: str) -> bool:
    # 和 TiFA 中文轉換器認得的範圍一致，「漢字」模式送進對齊器的字才不會被拒收
    return 0x4E00 <= ord(ch) <= 0x9FA5


def _build_mandarin(text: str) -> ReferenceLyrics:
    from .lyric_vendor.TiFA.g2p.converters.cpp_pinyin import STYLE_NORMAL

    engine = _pinyin_engine()
    original = [ch for ch in text if _is_cjk(ch)]
    # 整串一起查，多音字才能靠前後文的詞組判斷讀音
    readings = engine.query_raw(engine.simplify(original), style=STYLE_NORMAL)
    display, phonetic = [], []
    for ch, reading in zip(original, readings):
        syllable = reading[0].lower() if reading else ""
        if not syllable.isascii() or not syllable.isalpha():
            continue  # 字典裡沒有的字：唱不出對得上的拼音，直接略過
        display.append(ch)
        phonetic.append(syllable)
    return ReferenceLyrics(tuple(display), tuple(phonetic))


def _build_japanese(text: str, kashi_model_dir: str | None) -> ReferenceLyrics:
    from .lyric_vendor.ja_lyric_g2p import JaG2p

    kana, romaji = JaG2p(model_dir=kashi_model_dir).analyze_lyric_text(text)
    return ReferenceLyrics(tuple(kana), tuple(romaji))


def match_asr(asr: list[str], reference: ReferenceLyrics) -> ReferenceMatch | None:
    """在參考歌詞裡找出最像這段 ASR 的連續片段。

    用編輯距離做「半全域」對齊：ASR 必須整段用上，參考歌詞頭尾可以免費跳過。
    回傳和 ASR 音節配成對的參考音節（相同或被聽錯的都算）；ASR 多聽到的音節、
    以及參考歌詞裡 ASR 漏掉的音節都不輸出，讓結果維持和 ASR 差不多的音節數。
    完全相同的音節太少時視為找不到，回傳 None。
    """
    ref = reference.phonetic
    n, m = len(asr), len(ref)
    if n == 0 or m == 0:
        return None

    # 每個編輯（聽錯、多聽、漏聽）的代價都比「所有音節都相同」的獎勵加起來還大，
    # 所以先比編輯距離；距離相同時，再選完全相同的音節比較多的那種對法。
    edit, same_bonus = n + 1, -1

    def pair_cost(a: str, r: str) -> int:
        return same_bonus if a == r else edit

    # cost[i][j]：ASR 前 i 個音節對齊到「結束在參考第 j 個音節」的最小代價；第 0 列全為 0，代表參考歌詞的開頭可以免費跳過
    cost = [[0] * (m + 1) for _ in range(n + 1)]
    for i in range(1, n + 1):
        cost[i][0] = i * edit
        row, prev, a = cost[i], cost[i - 1], asr[i - 1]
        for j in range(1, m + 1):
            row[j] = min(
                prev[j - 1] + pair_cost(a, ref[j - 1]),  # 配對（相同或聽錯）
                prev[j] + edit,                          # ASR 多出來的音節
                row[j - 1] + edit,                       # ASR 漏掉的參考音節
            )

    last = cost[n]
    j = min(range(m + 1), key=lambda k: (last[k], k))  # 同分時取最早出現的位置（例如重複的副歌）

    pairs: list[int] = []
    exact = 0
    i = n
    while i > 0 and j > 0:
        here = cost[i][j]
        if here == cost[i - 1][j - 1] + pair_cost(asr[i - 1], ref[j - 1]):
            pairs.append(j - 1)
            exact += asr[i - 1] == ref[j - 1]
            i, j = i - 1, j - 1
        elif here == cost[i - 1][j] + edit:
            i -= 1
        else:
            j -= 1

    if not pairs or exact < MIN_MATCH_RATIO * n:
        return None
    pairs.reverse()
    return ReferenceMatch(
        display=[reference.display[k] for k in pairs],
        phonetic=[ref[k] for k in pairs],
    )

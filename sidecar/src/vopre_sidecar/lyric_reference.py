"""參考歌詞：拆成音節、轉成 ASR 用的拼寫，並找出每段 ASR 結果對應到哪幾個字。

- 中文：每個漢字一個音節，比對用不帶聲調的拼音；顯示保留使用者原本的字（繁體就是繁體）。
  簡體只在查拼音字典時於內部使用。
- 日文：每個音拍一個音節，比對用羅馬字，顯示用假名。
"""
from __future__ import annotations

import re
import sys
import threading
import unicodedata
from dataclasses import dataclass

MIN_MATCH_RATIO = 0.3  # ASR 音節至少要有這個比例和參考歌詞完全相同，才採用參考歌詞

_ENGINE_LOCK = threading.Lock()
_PINYIN_ENGINE = None
_JANOME_TOKENIZER = None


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


def _janome_tokenizer():
    global _JANOME_TOKENIZER
    with _ENGINE_LOCK:
        if _JANOME_TOKENIZER is None:
            from janome.tokenizer import Tokenizer

            _JANOME_TOKENIZER = Tokenizer()
        return _JANOME_TOKENIZER


def _kata_to_word_romaji(kata: str) -> str:
    """將一個詞的片假名讀音轉成自然羅馬拼音（促音雙寫子音、長音重複母音、不輸出 ASR 用的 cl）。"""
    from .lyric_vendor.ja_lyric_g2p import KATA_TO_ROMAJI

    pairs = []
    i = 0
    while i < len(kata):
        if i + 1 < len(kata) and kata[i:i + 2] in KATA_TO_ROMAJI:
            pairs.append((kata[i:i + 2], KATA_TO_ROMAJI[kata[i:i + 2]]))
            i += 2
        elif kata[i] in KATA_TO_ROMAJI:
            pairs.append((kata[i], KATA_TO_ROMAJI[kata[i]]))
            i += 1
        elif kata[i] == "ー":
            pairs.append(("ー", "ー"))
            i += 1
        else:
            ch = kata[i]
            if ch.isascii() and ch.isalpha():
                pairs.append((ch.lower(), ch.lower()))
            i += 1

    out = []
    for idx, (kana, rom) in enumerate(pairs):
        if kana == "ー":
            prev = out[-1] if out else ""
            if prev and prev[-1] in "aeiou":
                out.append(prev[-1])
            continue
        if rom == "cl":
            nxt = next((r for k, r in pairs[idx + 1:] if k != "ー" and r != "cl"), "")
            if nxt.startswith("ch"):
                out.append("t")
            elif nxt and nxt[0].isalpha():
                out.append(nxt[0])
            else:
                out.append("'")
            continue
        if rom == "n":
            nxt = next((r for k, r in pairs[idx + 1:] if k != "ー" and r != "cl"), "")
            out.append("n'" if nxt and nxt[0] in "aeiouy" else "n")
            continue
        out.append(rom)
    return "".join(out)


def _is_latin_token(text: str) -> bool:
    return any(ch.isascii() and ch.isalnum() for ch in text) and all(
        (ch.isascii() and ch.isalnum()) or ch in "'-’" for ch in text
    )


def _merge_japanese_tokens(tokens):
    """將 Janome 切出的動詞／形容詞活用尾（助動詞、非自立動詞、促音結尾、接尾詞）與英文縮寫合併回詞幹。"""
    from .lyric_vendor.ja_lyric_g2p import is_japanese_char

    words = []  # [surface, reading, pos0, pos_full]
    had_space = False
    for tok in tokens:
        surf = tok.surface
        if not surf.strip():
            had_space = True
            continue
        pos_full = tok.part_of_speech
        pos0 = pos_full.split(",", 1)[0]
        if not had_space and words and surf in ("'", "’", "-") and _is_latin_token(words[-1][0]):
            words[-1][0] += surf
            words[-1][1] = ""
            continue
        is_word_char = any(is_japanese_char(ch) or ch.isalnum() for ch in surf)
        if not is_word_char:
            had_space = True
            continue

        reading = tok.phonetic if tok.phonetic != "*" else (tok.reading if tok.reading != "*" else "")
        should_merge = False
        if not had_space and words:
            prev_surf, prev_read, prev_pos0, _ = words[-1]
            if _is_latin_token(prev_surf) and _is_latin_token(surf):
                should_merge = True
            elif prev_surf.endswith(("っ", "ッ")) or prev_read.endswith("ッ"):
                should_merge = True
            elif pos0 == "助動詞" and prev_pos0 in ("動詞", "形容詞", "助動詞"):
                should_merge = True
            elif pos_full.startswith("動詞,非自立") and prev_pos0 in ("動詞", "助動詞"):
                should_merge = True
            elif pos_full.startswith("名詞,接尾") and prev_pos0 == "名詞" and not prev_surf.isdigit():
                should_merge = True
            elif prev_pos0 == "接頭詞" and pos0 in ("名詞", "形容詞"):
                should_merge = True

        if should_merge:
            words[-1][0] += surf
            if words[-1][1] and reading:
                words[-1][1] += reading
            else:
                words[-1][1] = ""
            words[-1][2] = pos0
            words[-1][3] = pos_full
        else:
            words.append([surf, reading, pos0, pos_full])
        had_space = False
    return words


def _align_kashi_readings(norm_text: str, words: list[list[str]], kashi_model_dir: str | None):
    """用 kashi-g2p-onnx 補全詞組讀音（漢字／外來語更準），並對齊回 Janome 詞邊界。"""
    from .lyric_vendor.ja_lyric_g2p import JaG2p
    from .lyric_vendor.ja_onnx_g2p import get_ja_onnx_runtime

    runtime = get_ja_onnx_runtime(kashi_model_dir)
    if runtime is None:
        return None
    try:
        edges = runtime.predict(norm_text).get("edges") or []
    except Exception as exc:
        print(f"[sidecar] kashi-g2p failed, using Janome's readings: {exc}", file=sys.stderr, flush=True)
        return None
    if "".join(e["surface"] for e in edges) != norm_text:
        return None

    # 依字元區間對齊；若邊界交叉則合併到最小共同區間，絕不把跨詞讀音切壞
    edge_spans = []
    pos = 0
    for e in edges:
        s = e["surface"]
        edge_spans.append((pos, pos + len(s), s, e["reading"]))
        pos += len(s)

    word_spans = []
    cursor = 0
    for surf, read, pos0, _ in words:
        idx = norm_text.find(surf, cursor)
        if idx < 0:
            return None
        word_spans.append((idx, idx + len(surf), surf, read, pos0))
        cursor = idx + len(surf)

    out = []
    ei = 0
    wi = 0
    while wi < len(word_spans):
        ws, we, w_surf, w_read, w_pos0 = word_spans[wi]
        while ei < len(edge_spans) and edge_spans[ei][1] <= ws:
            ei += 1
        if ei >= len(edge_spans):
            out.append((w_surf, w_read or w_surf))
            wi += 1
            continue

        cur_end = max(we, edge_spans[ei][1])
        combined_surf = [w_surf]
        while True:
            grew = False
            while wi + 1 < len(word_spans) and word_spans[wi + 1][0] < cur_end:
                wi += 1
                combined_surf.append(word_spans[wi][2])
                if word_spans[wi][1] > cur_end:
                    cur_end = word_spans[wi][1]
                    grew = True
            ej = ei
            while ej < len(edge_spans) and edge_spans[ej][0] < cur_end:
                if edge_spans[ej][1] > cur_end:
                    cur_end = edge_spans[ej][1]
                    grew = True
                ej += 1
            if not grew:
                break

        readings = []
        while ei < len(edge_spans) and edge_spans[ei][0] < cur_end:
            e_read = edge_spans[ei][3]
            if len(combined_surf) == 1 and w_pos0 == "助詞" and w_surf == "は":
                e_read = "わ"
            elif len(combined_surf) == 1 and w_pos0 == "助詞" and w_surf == "へ":
                e_read = "え"
            readings.append(e_read)
            ei += 1
        kata = JaG2p._hiragana_to_katakana("".join(readings))
        out.append(("".join(combined_surf), kata))
        wi += 1
    return out


def _format_japanese_romaji(line: str, kashi_model_dir: str | None = None) -> str:
    from .lyric_vendor.ja_lyric_g2p import JaG2p, is_japanese_char

    norm = unicodedata.normalize("NFKC", re.sub(r"\s+", " ", str(line or ""))).replace("|", "").strip()
    if not norm:
        return ""

    words = _merge_japanese_tokens(_janome_tokenizer().tokenize(norm))
    if not words:
        return ""

    aligned = _align_kashi_readings(norm, words, kashi_model_dir)
    if aligned is None:
        aligned = []
        for surf, read, pos0, _ in words:
            if pos0 == "助詞" and surf == "は":
                read = "ワ"
            elif pos0 == "助詞" and surf == "へ":
                read = "エ"
            aligned.append((surf, read or JaG2p._hiragana_to_katakana(surf)))

    romaji_words = []
    for surf, kata in aligned:
        if not any(is_japanese_char(ch) for ch in surf):
            if any(ch.isalnum() for ch in surf):
                romaji_words.append(surf)
            continue
        rom = _kata_to_word_romaji(JaG2p._hiragana_to_katakana(kata))
        if rom:
            romaji_words.append(rom)
        elif any(ch.isalnum() for ch in surf):
            romaji_words.append(surf)
    return " ".join(romaji_words)


def _format_mandarin_pinyin(line: str) -> str:
    from .lyric_vendor.TiFA.g2p.converters.cpp_pinyin import STYLE_NORMAL

    engine = _pinyin_engine()
    cjk_chars = [ch for ch in line if _is_cjk(ch)]
    readings = engine.query_raw(engine.simplify(cjk_chars), style=STYLE_NORMAL) if cjk_chars else []
    cjk_idx = 0
    out = []
    i = 0
    while i < len(line):
        ch = line[i]
        if _is_cjk(ch):
            reading = readings[cjk_idx] if cjk_idx < len(readings) else ()
            cjk_idx += 1
            syllable = reading[0].lower() if reading else ""
            if syllable.isascii() and syllable.isalpha():
                out.append(syllable)
            i += 1
        elif ch.isascii() and ch.isalnum():
            j = i + 1
            while j < len(line) and (
                (line[j].isascii() and line[j].isalnum())
                or (line[j] in "'-’" and j + 1 < len(line) and line[j + 1].isascii() and line[j + 1].isalnum())
            ):
                j += 1
            out.append(line[i:j])
            i = j
        else:
            i += 1
    return " ".join(out)


def format_romanization(line: str, language: str, kashi_model_dir: str | None = None) -> str:
    """將單行歌詞轉成適合人類閱讀的拼音（日文以詞為單位輸出羅馬拼音、中文逐字拼音，非日／中文詞組保留原文大小寫）。"""
    text = re.sub(r"\s+", " ", str(line or "")).strip()
    if not text:
        return ""
    if language == "ja":
        return _format_japanese_romaji(text, kashi_model_dir=kashi_model_dir)
    if language == "zh":
        return _format_mandarin_pinyin(text)
    ref = build_reference(text, language, kashi_model_dir=kashi_model_dir)
    return " ".join(ref.phonetic)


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
    from .lyric_vendor.ja_lyric_g2p import JaG2p, is_numeric_like

    kana, romaji = JaG2p(model_dir=kashi_model_dir).analyze_lyric_text(text)
    # G2P 會把部分阿拉伯數字和「〇」原樣留下（「1人」→ "1", "hi", "to"）；對齊器沒有數字音素，整句會對不齊
    pairs = [(k, r) for k, r in zip(kana, romaji) if not any(is_numeric_like(ch) for ch in r)]
    return ReferenceLyrics(tuple(k for k, _ in pairs), tuple(r for _, r in pairs))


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

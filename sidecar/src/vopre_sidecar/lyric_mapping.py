"""
GAME-first 單調動態規劃歌詞對齊與同音連唱切分模組（Adapted from Vocal2Midi）。

Copyright 2026 Xiantaidu (original lyric_mapping.py & vowel-nucleus alignment
from Xiantaidu/Vocal2Midi, licensed under Apache-2.0).

設計原則：
1. GAME 產出的音高與邊界為主體：絕不改動音高，只將音節歌詞貼上最合適的起音或切分點。
2. 同音連唱切分：若兩個音節在連續同音長音內跨母音核唱出，只在母音核起點切開該音符，
   保留原音高與力度（velocity）。
3. 無法對齊的音節安全丟棄，絕不硬往後推移導致整段歌詞錯位；音節間的轉音補上 `"-"`，
   非歌詞區段保持 `""`。
"""
import math
from dataclasses import dataclass, field

import numpy as np

from .vocal_postproc import VocalNote

SUSTAIN_LYRIC = "-"
SYLLABLE_LYRIC = "+"

_NON_LYRIC_TOKENS = {"SP", "AP", "EP", "GS", "br", "sil", "pau", "cl"}
_SINGABLE_JA_PHONEMES = {"a", "i", "u", "e", "o"}
_SINGABLE_ZH_VOWELS = set("aeiouv")

MIN_FRAGMENT_SEC = 0.06
MAX_SHIFT_SEC = 0.35
SPLIT_PENALTY = 0.08
DROP_COST = 0.5
ORPHAN_COST = 0.3
TERRITORY_TOLERANCE_SEC = 0.08


@dataclass(frozen=True)
class LyricOptions:
    """選用式歌詞辨識與對齊設定（對應 data-model.md LyricOptions，預設關閉）。"""
    enabled: bool = False
    language: str = "ja"        # "zh" | "ja"
    output_mode: str = "auto"   # ZH: "hanzi" | "pinyin"; JA: "kana" | "romaji"
    reference_lyrics: str = ""

    def resolved_output_mode(self) -> str:
        lang = str(self.language or "ja").strip().lower()
        mode = str(self.output_mode or "auto").strip().lower()
        if lang == "zh":
            return mode if mode in ("hanzi", "pinyin") else "hanzi"
        return mode if mode in ("kana", "romaji") else "kana"


@dataclass(frozen=True)
class LyricUnit:
    """強制對齊器產出的可唱音節單位（對應 data-model.md LyricUnit）。"""
    start: float
    end: float
    lyric: str
    group: int
    head_lyric: str = ""


@dataclass
class MappingStats:
    units: int = 0
    notes: int = 0
    matched: int = 0
    splits: int = 0
    dropped: list = field(default_factory=list)
    unlabeled: int = 0


def sanitize_display_tokens(tokens) -> list[str]:
    """移除氣口標記 (AP/EP/SP) 與純標點符号，避免混淆轉音記號 `-` 或 `+`。"""
    cleaned = []
    for token in tokens or []:
        text = str(token or "").strip()
        if text in _NON_LYRIC_TOKENS or not any(ch.isalnum() and ch != "ー" for ch in text):
            continue
        cleaned.append(text)
    return cleaned


def _normalize_phone_text(phone_text: str) -> str:
    return str(phone_text or "").split("/")[-1].strip()


def _is_singable_phone(phone_text: str, language: str | None) -> bool:
    phone_raw = _normalize_phone_text(phone_text)
    phone = phone_raw.lower()
    lang = (language or "").lower()
    if not phone or phone == "sp":
        return False
    if lang == "ja":
        return phone in _SINGABLE_JA_PHONEMES or phone_raw == "N"
    if phone in {"n", "ng", "m"}:
        return False
    return any(ch in _SINGABLE_ZH_VOWELS for ch in phone)


def _find_word_nucleus_start(word, language: str | None) -> float | None:
    phonemes = getattr(word, "phonemes", None) or []
    for phoneme in phonemes:
        if _is_singable_phone(getattr(phoneme, "text", ""), language):
            return float(phoneme.start)
    return None


def _extract_vowel_boundaries(result_word, original_chars: list[str], language: str | None = None):
    word_durs = []
    word_vuvs = []
    lyrics = []
    char_idx = 0
    last_end = 0.0
    ignore_tokens = {"SP", "AP", "EP", "br", "sil", "pau"}

    is_romaji = (
        (language or "").lower() == "ja"
        and len(original_chars) > 0
        and all(c.isascii() or c == "" for c in original_chars)
        and all(getattr(w, "text", "").isascii() for w in result_word if getattr(w, "text", "") and w.text not in ignore_tokens)
    )

    for i, word in enumerate(result_word):
        if word.text in ignore_tokens:
            if word.end > last_end:
                word_durs.append(word.end - last_end)
                word_vuvs.append(0)
                lyrics.append("")
                last_end = word.end
            continue

        vowel_start = _find_word_nucleus_start(word, language)
        if vowel_start is None:
            if word.end > last_end:
                word_durs.append(word.end - last_end)
                word_vuvs.append(0)
                lyrics.append("")
                last_end = word.end
            continue

        if vowel_start > last_end + 0.005:
            word_durs.append(vowel_start - last_end)
            word_vuvs.append(0)
            lyrics.append("")
        elif vowel_start < last_end:
            vowel_start = last_end

        next_vowel_start = float(word.end)
        if i + 1 < len(result_word):
            next_w = result_word[i + 1]
            if next_w.text not in ignore_tokens:
                next_nucleus = _find_word_nucleus_start(next_w, language)
                if next_nucleus is not None:
                    next_vowel_start = next_nucleus

        note_end = next_vowel_start
        if i + 1 < len(result_word) and result_word[i + 1].text in ignore_tokens:
            note_end = float(word.end)

        dur = max(0.0, note_end - vowel_start)
        if dur <= 0.0:
            continue

        word_durs.append(dur)
        word_vuvs.append(1)
        if is_romaji:
            while char_idx < len(original_chars) and original_chars[char_idx].lower() != word.text.lower():
                char_idx += 1
            if char_idx < len(original_chars):
                lyrics.append(original_chars[char_idx])
                char_idx += 1
            else:
                lyrics.append(word.text)
        else:
            if char_idx < len(original_chars):
                lyrics.append(original_chars[char_idx])
                char_idx += 1
            else:
                lyrics.append(word.text)
        last_end = note_end

    return word_durs, word_vuvs, lyrics


def build_lyric_units(result_word, display_tokens, language: str, offset: float = 0.0) -> list[LyricUnit]:
    """將強制對齊器輸出的詞邊界轉為附帶絕對秒數的 LyricUnit 清單（以母音核起點為錨點）。"""
    words = []
    for w in result_word or []:
        try:
            s, e = float(w.start), float(w.end)
        except (TypeError, ValueError, AttributeError):
            continue
        if math.isfinite(s) and math.isfinite(e) and e > s:
            words.append(w)
    if not words:
        return []
    words.sort(key=lambda w: float(w.start))

    durs, vuvs, lyrics = _extract_vowel_boundaries(
        words, sanitize_display_tokens(display_tokens), language=language,
    )
    units: list[LyricUnit] = []
    cursor = float(offset)
    group = -1
    head_lyric = ""
    for dur, vuv, lyric in zip(durs, vuvs, lyrics):
        start, cursor = cursor, cursor + float(dur)
        if not vuv or dur <= 0.0:
            continue
        lyric = str(lyric or "").strip()
        if lyric != SYLLABLE_LYRIC or group < 0:
            group += 1
            head_lyric = lyric if lyric != SYLLABLE_LYRIC else ""
        units.append(LyricUnit(start=start, end=cursor, lyric=lyric, group=group, head_lyric=head_lyric))
    return units


def _in_territory(unit: LyricUnit | None, t: float) -> bool:
    return unit is not None and (unit.start - TERRITORY_TOLERANCE_SEC) <= t < (unit.end + TERRITORY_TOLERANCE_SEC)


def _match_cost(unit: LyricUnit, t: float, is_split: bool) -> float:
    shift = abs(t - unit.start)
    inside = (unit.start - TERRITORY_TOLERANCE_SEC) <= t < unit.end
    if shift > MAX_SHIFT_SEC and not inside:
        return math.inf
    return shift + (SPLIT_PENALTY if is_split else 0.0)


def _skip_cost(prev_unit: LyricUnit | None, candidate) -> float:
    t, _note_idx, is_split = candidate
    if is_split:
        return 0.0
    if _in_territory(prev_unit, t):
        return 0.0
    return ORPHAN_COST


def _build_candidates(notes: list[VocalNote], units: list[LyricUnit]) -> list[tuple[float, int, bool]]:
    candidates = [(note.start, idx, False) for idx, note in enumerate(notes)]
    onsets = np.asarray([note.start for note in notes], dtype=np.float64)
    for unit in units:
        idx = int(np.searchsorted(onsets, unit.start, side="right")) - 1
        if idx < 0:
            continue
        note = notes[idx]
        if (unit.start - note.start) >= MIN_FRAGMENT_SEC and (note.end - unit.start) >= MIN_FRAGMENT_SEC:
            candidates.append((unit.start, idx, True))
    candidates.sort(key=lambda c: (c[0], c[2]))

    kept = []
    last_cut: dict[int, float] = {}
    for t, idx, is_split in candidates:
        if is_split and (t - last_cut.get(idx, notes[idx].start)) < MIN_FRAGMENT_SEC:
            continue
        last_cut[idx] = t
        kept.append((t, idx, is_split))
    return kept


def _solve_dp(units: list[LyricUnit], candidates: list[tuple[float, int, bool]]) -> tuple[dict[int, int], list[int]]:
    n_u, n_c = len(units), len(candidates)
    inf = math.inf
    cost = [[inf] * (n_c + 1) for _ in range(n_u + 1)]
    back = [[0] * (n_c + 1) for _ in range(n_u + 1)]
    cost[0][0] = 0.0

    for i in range(n_u + 1):
        prev_unit = units[i - 1] if i > 0 else None
        for k in range(n_c + 1):
            base = cost[i][k]
            if base == inf:
                continue
            if i < n_u and k < n_c:
                val = base + _match_cost(units[i], candidates[k][0], candidates[k][2])
                if val < cost[i + 1][k + 1]:
                    cost[i + 1][k + 1] = val
                    back[i + 1][k + 1] = 1
            if i < n_u:
                val = base + DROP_COST
                if val < cost[i + 1][k]:
                    cost[i + 1][k] = val
                    back[i + 1][k] = 2
            if k < n_c:
                val = base + _skip_cost(prev_unit, candidates[k])
                if val < cost[i][k + 1]:
                    cost[i][k + 1] = val
                    back[i][k + 1] = 3

    matched: dict[int, int] = {}
    dropped: list[int] = []
    i, k = n_u, n_c
    while i > 0 or k > 0:
        step = back[i][k]
        if step == 1:
            i, k = i - 1, k - 1
            matched[k] = i
        elif step == 2:
            i -= 1
            dropped.append(i)
        else:
            k -= 1
    dropped.reverse()
    return matched, dropped


def map_lyrics_to_notes(
    notes: list[VocalNote],
    units: list[LyricUnit],
    stats: MappingStats | None = None,
) -> list[VocalNote]:
    """
    依 GAME-first 單調 DP 將 LyricUnit 貼附到 VocalNote：
    - 音高與力度完全不改動
    - 若長音內被強制對齊器切過兩個以上可唱音節，於母音核邊界切開該音符
    - 無法對齊的音節直接略過，不會造成後續音符集體錯位
    """
    stats = stats if stats is not None else MappingStats()
    valid_notes = sorted(
        (n for n in notes if math.isfinite(n.start) and math.isfinite(n.end) and n.end > n.start),
        key=lambda n: n.start,
    )
    stats.units += len(units)
    stats.notes += len(valid_notes)
    if not units or not valid_notes:
        stats.dropped.extend(u.lyric for u in units)
        stats.unlabeled += len(valid_notes)
        return [VocalNote(n.start, n.end, n.pitch, n.velocity, n.lyric) for n in valid_notes]

    candidates = _build_candidates(valid_notes, units)
    matched, dropped = _solve_dp(units, candidates)
    stats.matched += len(matched)

    surviving_groups = {units[idx].group for idx in matched.values()}
    for idx in dropped:
        lost = units[idx].group not in surviving_groups
        stats.dropped.append((units[idx].head_lyric or units[idx].lyric) if lost else SYLLABLE_LYRIC)

    cuts: list[list[tuple[float, int | None]]] = [[] for _ in valid_notes]
    for k, (t, note_idx, is_split) in enumerate(candidates):
        if is_split and k not in matched:
            continue
        if is_split:
            stats.splits += 1
        cuts[note_idx].append((t, matched.get(k)))

    fragments = []  # [start, end, pitch, velocity, note_idx, unit_idx]
    for note_idx, note in enumerate(valid_notes):
        pts = sorted(cuts[note_idx], key=lambda c: c[0])
        for pos, (s, unit_idx) in enumerate(pts):
            e = pts[pos + 1][0] if pos + 1 < len(pts) else note.end
            fragments.append([s, e, note.pitch, note.velocity, note_idx, unit_idx])

    result: list[VocalNote] = []
    seen_groups: set[int] = set()
    last_unit: LyricUnit | None = None
    for pos, (s, e, pitch, velocity, note_idx, unit_idx) in enumerate(fragments):
        if unit_idx is None:
            nxt = fragments[pos + 1] if pos + 1 < len(fragments) else None
            if _in_territory(last_unit, s):
                lyric = SUSTAIN_LYRIC
            elif nxt is not None and nxt[4] == note_idx and nxt[5] is not None:
                nxt[0] = s
                continue
            else:
                lyric = ""
                stats.unlabeled += 1
            result.append(VocalNote(s, e, pitch, velocity, lyric))
            continue

        unit = units[unit_idx]
        if unit.group not in seen_groups:
            seen_groups.add(unit.group)
            lyric = unit.head_lyric or unit.lyric
        else:
            lyric = unit.lyric if unit.lyric == SYLLABLE_LYRIC else SUSTAIN_LYRIC
        last_unit = unit
        result.append(VocalNote(s, e, pitch, velocity, lyric))

    return result

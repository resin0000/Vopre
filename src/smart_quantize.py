"""
Smart rhythmic alignment quantizer (adapted from Vocal2Midi).

Copyright 2026 Xiantaidu (original smart_quantize.py from Xiantaidu/Vocal2Midi,
licensed under the Apache License, Version 2.0).
Adapted for Vopre with phrase-chunked floating-point second API and grid-refinement
fallback.

Aligns note boundaries of a monophonic melody (lead vocal or an individual backing
vocal lane) to rhythmically important positions (beat, 8th, 16th, 32nd, 64th, 128th)
via global dynamic programming while preserving rests and minimizing deviation from
the original performance.
"""
from dataclasses import dataclass, field
from fractions import Fraction
from typing import List, Optional, Sequence, Tuple

# --------------------------------------------------------------------------
# Time constants (fixed integer scale keeps arithmetic exact)
# --------------------------------------------------------------------------
QUARTER = 705_600_000             # one quarter note (the beat)
GRID = 22_050_000                 # QUARTER // 32, the correction grid (a 128th note)
BAND = 16                         # search band for durations / windows (±16 columns)
NEG_INF = -1.0e10                 # DP initial value
FAIL_THRESHOLD = -1.0e9           # best score below this -> failure
TICKS_PER_QUARTER = QUARTER


def lam_from_simplicity(s: float) -> float:
    """Strength slider s in [0,5] -> weight lambda = 0.5 * 10^(s/5) (log scale)."""
    return 0.5 * (10.0 ** (s / 5.0))


def metric_bonus(abs_pos: int, lam: float) -> float:
    """Rhythmic-importance ladder M(p); p = absolute position mod QUARTER."""
    p = abs_pos % QUARTER
    if p == 0:
        return 0.0
    if p % (QUARTER // 2) == 0:
        return -0.05 * lam
    if p % (QUARTER // 4) == 0:
        return -0.1 * lam
    if p % (QUARTER // 8) == 0:
        return -0.2 * lam
    if p % (QUARTER // 16) == 0:
        return -0.4 * lam
    return -0.8 * lam


def metric_level(abs_pos: int) -> str:
    """Debug helper: name of the beat level a position sits on."""
    p = abs_pos % QUARTER
    if p == 0:
        return "beat"
    if p % (QUARTER // 2) == 0:
        return "8th"
    if p % (QUARTER // 4) == 0:
        return "16th"
    if p % (QUARTER // 8) == 0:
        return "32nd"
    if p % (QUARTER // 16) == 0:
        return "64th"
    return "128th"


@dataclass
class Result:
    ok: bool
    notes: List[Tuple[int, int]] = field(default_factory=list)   # new (start, end)
    detail: List[dict] = field(default_factory=list)             # per-record debug info
    message: str = ""


def smart_quantize(
    notes: Sequence[Tuple[int, int]],
    simplicity: float = 0.0,
) -> Result:
    """
    Core DP algorithm. notes: [(start, end), ...] in the same tick scale as
    QUARTER/GRID (use smart_quantize_musical or quantize_notes_smart for DAW
    ticks or seconds).
    """
    lam = lam_from_simplicity(simplicity)
    if not notes:
        return Result(ok=False, message="empty selection")

    # ---- 1. Record chain (sort + gap records) ----
    order = sorted(range(len(notes)), key=lambda i: notes[i][0])
    records: List[Tuple[int, int, Optional[int]]] = []
    for i in order:
        s, e = notes[i]
        e = max(s, e)
        if records and s > records[-1][1]:
            records.append((records[-1][1], s, None))   # gap record
        records.append((s, e, i))
    R = len(records)

    # ---- 2. Anchor and total column count ----
    first = records[0][0]
    if first >= 0:
        anchor = (first + GRID // 2) // GRID * GRID
    else:
        anchor = -(((-first) + GRID // 2) // GRID * GRID)
    rel = [(s - anchor, e - anchor) for s, e, _ in records]
    span = rel[-1][1]
    if span > 0:
        col_count = (span + GRID // 2) // GRID
    elif span < 0:
        col_count = -((-span + GRID // 2) // GRID)
    else:
        col_count = 0
    if col_count <= 0:
        return Result(ok=False, message="degenerate span")

    # ---- Legal column windows (±16-column band, clipped to [0, col_count)) ----
    lo = [max(0, r0 // GRID - BAND) for r0, _ in rel]
    hi = [min(col_count, r1 // GRID + BAND) for _, r1 in rel]
    hi = [max(l, h) for l, h in zip(lo, hi)]

    # ---- 3/4/5. DP ----
    S0: List[dict] = [dict() for _ in range(R)]
    S1: List[dict] = [dict() for _ in range(R)]
    BP: List[dict] = [dict() for _ in range(R)]

    dur_ticks = [r1 - r0 for r0, r1 in rel]

    for r in range(R):
        wlo, whi = lo[r], hi[r]
        dcols = dur_ticks[r] // GRID
        j_lo = max(1, dcols - BAND)
        j_hi = dcols + BAND
        for c in range(wlo, whi):
            if r == 0:
                if c == 0:
                    d = abs(0 - rel[0][0])
                    s0 = metric_bonus(anchor, lam) - 0.5 * (d / QUARTER) ** 2
                else:
                    s0 = NEG_INF
            else:
                prev = S1[r - 1].get(c - 1, NEG_INF)
                pos = anchor + GRID * c
                d = abs(GRID * c - rel[r][0])
                s0 = prev + metric_bonus(pos, lam) - 0.5 * (d / QUARTER) ** 2
            S0[r][c] = s0 if s0 > NEG_INF else NEG_INF

            best, best_start = NEG_INF, None
            for j in range(j_lo, j_hi):
                scol = c - j + 1
                if scol < wlo:
                    break
                cand = S0[r].get(scol, NEG_INF)
                if cand <= NEG_INF:
                    continue
                dd = abs(GRID * j - dur_ticks[r])
                cand -= (dd / QUARTER) ** 2
                if cand > best:
                    best, best_start = cand, scol
            end_pos = anchor + GRID * (c + 1)
            d_end = abs(GRID * (c + 1) - rel[r][1])
            s1 = best - 0.5 * (d_end / QUARTER) ** 2 + metric_bonus(end_pos, lam)
            S1[r][c] = s1 if s1 > NEG_INF else NEG_INF
            BP[r][c] = best_start

    # ---- 6. Free final end: backtrack from best cell of last row ----
    if not S1[R - 1]:
        return Result(ok=False, message="quantize failed: empty terminal DP state")
    last_col, final = max(S1[R - 1].items(), key=lambda kv: kv[1])
    if final < FAIL_THRESHOLD:
        return Result(
            ok=False,
            message="quantize failed: overlapping notes make the rhythmic chain infeasible",
        )

    start_cols = [0] * R
    end_col = last_col
    for r in range(R - 1, -1, -1):
        sc = BP[r][end_col]
        if sc is None:
            return Result(ok=False, message="backtrack failed")
        start_cols[r] = sc
        end_col = sc - 1

    # ---- 7. Write-back ----
    new_pairs = []
    for r in range(R):
        start = anchor + GRID * start_cols[r]
        if r < R - 1:
            end = anchor + GRID * start_cols[r + 1]
        else:
            end = anchor + GRID * (last_col + 1)
        new_pairs.append((start, end))

    out: List[Tuple[int, int]] = [(0, 0)] * len(notes)
    detail = []
    for r, (_, _, idx) in enumerate(records):
        if idx is not None:
            out[idx] = new_pairs[r]
        detail.append({
            "record": r,
            "note_index": idx,
            "orig": records[r][:2],
            "new": new_pairs[r],
            "start_col": start_cols[r],
            "start_level": metric_level(new_pairs[r][0]),
        })

    moved = sum(
        1 for r, (_, _, idx) in enumerate(records)
        if idx is not None and new_pairs[r] != records[r][:2]
    )
    return Result(
        ok=True,
        notes=out,
        detail=detail,
        message=f"lambda={lam_from_simplicity(simplicity):.4g}, {moved}/{len(notes)} notes moved",
    )


def smart_quantize_musical(
    notes: Sequence[Tuple[int, int]],
    simplicity: float = 0.0,
    ticks_per_quarter: int = 480,
) -> Result:
    """Convert any PPQ scale -> internal scale -> smart_quantize -> convert back."""
    scale = Fraction(TICKS_PER_QUARTER, ticks_per_quarter)
    eng = [(int(Fraction(s) * scale), int(Fraction(e) * scale)) for s, e in notes]
    res = smart_quantize(eng, simplicity=simplicity)
    if res.ok:
        inv = Fraction(ticks_per_quarter, TICKS_PER_QUARTER)
        res.notes = [(int(Fraction(s) * inv), int(Fraction(e) * inv)) for s, e in res.notes]
        for d in res.detail:
            d["orig"] = tuple(int(Fraction(x) * inv) for x in d["orig"])
            d["new"] = tuple(int(Fraction(x) * inv) for x in d["new"])
    return res


def _choose_effective_grid_div(phrase_durs_beats: Sequence[float], base_grid_div: int) -> int:
    """
    Pick target grid subdivision for a phrase: start at base_grid_div (default 4 = 1/16)
    and automatically refine to 8 (1/32) or 16 (1/64) if the phrase contains short grace
    notes so fast vocal ornaments are never collapsed.
    """
    allowed = (4, 8, 16)
    eff = base_grid_div if base_grid_div in allowed else 4
    if not phrase_durs_beats:
        return eff
    min_dur = min(phrase_durs_beats)
    if min_dur < 0.75 / eff and eff < 8:
        eff = 8
    if min_dur < 0.75 / eff and eff < 16:
        eff = 16
    return eff


def _quantize_phrase_ticks(
    phrase: Sequence[Tuple[float, float, float]],
    beat_sec: float,
    simplicity: float,
    grid_div: int,
) -> List[Tuple[float, float, float]]:
    """Quantize one non-overlapping phrase in seconds via smart_quantize_musical."""
    ppq = 480
    sec_per_tick = beat_sec / ppq

    # Build sanitized non-overlapping tick pairs (minimum 1 grid unit = 15 ticks when possible)
    durs_beats = [max(1e-4, (e - s) / beat_sec) for s, e, _ in phrase]
    eff_div = _choose_effective_grid_div(durs_beats, grid_div)

    # Scale simplicity gently downward when fine grace-note subdivision is required
    # so 32nd/64th ornaments aren't over-snapped onto 8th/16th beats.
    eff_simplicity = float(simplicity)
    if eff_div == 8:
        eff_simplicity = min(eff_simplicity, 2.5)
    elif eff_div >= 16:
        eff_simplicity = min(eff_simplicity, 1.5)

    # Enforce strict monotonicity on input ticks and close tiny consonant
    # micro-gaps (< 50 ms and < 40% of a 1/16th note) so DP does not inflate
    # consonant articulations into 1/16th rests, while preserving real rests.
    micro_gap_ticks = int(round(min(0.05, 0.4 * (beat_sec / 4.0)) / sec_per_tick))
    sanitized_ticks: List[Tuple[int, int]] = []
    min_tick_dur = max(15, ppq // max(eff_div * 2, 8))  # >= 128th note (15 ticks)
    for idx, (s, e, _p) in enumerate(phrase):
        s_t = max(0, int(round(max(0.0, float(s)) / sec_per_tick)))
        e_t = max(s_t + 1, int(round(max(float(s) + 1e-4, float(e)) / sec_per_tick)))
        if sanitized_ticks:
            prev_s, prev_e = sanitized_ticks[-1]
            if s_t < prev_e:
                if s_t > prev_s:
                    sanitized_ticks[-1] = (prev_s, s_t)
                else:
                    s_t = prev_e
                    e_t = max(e_t, s_t + 1)
            elif 0 < (s_t - prev_e) <= micro_gap_ticks:
                sanitized_ticks[-1] = (prev_s, s_t)
        if e_t - s_t < min_tick_dur:
            next_s_t = (
                int(round(max(0.0, float(phrase[idx + 1][0])) / sec_per_tick))
                if idx + 1 < len(phrase) else None
            )
            target_e = s_t + min(min_tick_dur, 15)
            if next_s_t is not None and next_s_t > s_t:
                e_t = min(max(e_t, target_e), next_s_t)
            else:
                e_t = max(e_t, target_e)
        sanitized_ticks.append((s_t, e_t))

    # Prepend a beat-aligned lead-in dummy record (shifted by +ppq so >= 0) so
    # phrase note 0 can snap freely onto strong beats instead of being locked
    # to a 128th-note anchor.
    first_s = sanitized_ticks[0][0]
    lead_shift = ppq  # 1 quarter note (0 mod QUARTER -> metric_bonus invariant)
    shifted = [(s + lead_shift, e + lead_shift) for s, e in sanitized_ticks]
    lead_start = max(0, ((first_s + lead_shift) // ppq - 1) * ppq)
    dp_input = [(lead_start, shifted[0][0])] + shifted

    # Try DP at chosen simplicity, then refine (lower simplicity) on failure
    attempts = [eff_simplicity]
    if eff_simplicity > 1.5:
        attempts.append(1.0)
    if eff_simplicity > 0.0:
        attempts.append(0.0)

    res = None
    for simp in attempts:
        res = smart_quantize_musical(dp_input, simplicity=simp, ticks_per_quarter=ppq)
        if res.ok and len(res.notes) == len(dp_input):
            break

    if res is not None and res.ok and len(res.notes) == len(dp_input):
        out: List[Tuple[float, float, float]] = []
        for (ns_t, ne_t), (_os, _oe, pitch) in zip(res.notes[1:], phrase):
            ns = max(0.0, (ns_t - lead_shift) * sec_per_tick)
            ne = max(ns + 1e-3, (ne_t - lead_shift) * sec_per_tick)
            out.append((ns, ne, pitch))
        return out

    # Safe fallback: return original non-overlapping phrase times unchanged
    fallback: List[Tuple[float, float, float]] = []
    for s, e, p in phrase:
        ns = max(0.0, float(s))
        if fallback and ns < fallback[-1][1]:
            ns = fallback[-1][1]
        ne = max(ns + 1e-3, float(e))
        fallback.append((ns, ne, p))
    return fallback


def quantize_notes_smart(
    notes: Sequence[Tuple[float, float, float]],
    bpm: float,
    simplicity: float = 2.0,
    grid_div: int = 4,
    phrase_gap_beats: float = 2.0,
) -> List[Tuple[float, float, float]]:
    """
    Phrase-chunked smart rhythmic quantization for monophonic vocal notes.

    Parameters
    ----------
    notes : sequence of (start_sec, end_sec, pitch)
        Bar-1 aligned vocal notes (t = 0.0 at bar 1 beat 1).
    bpm : float
        Fixed song tempo in beats per minute.
    simplicity : float
        Rhythmic simplification strength in [0.0, 5.0] (default 2.0).
    grid_div : int
        Target base subdivision per quarter note (4 = 1/16, 8 = 1/32, 16 = 1/64).
        Automatically refines to finer levels when a phrase contains short notes.
    phrase_gap_beats : float
        Rest gap threshold (in beats) used to split phrases into independent DP runs.

    Returns
    -------
    list of (start_sec, end_sec, pitch)
        Strictly 1-to-1 with input length, guaranteed non-overlapping
        (0.0 <= out[i][0] < out[i][1] <= out[i+1][0]).
    """
    if not notes or not bpm or float(bpm) <= 0.0:
        return list(notes)

    beat_sec = 60.0 / float(bpm)
    gap_sec = max(0.25, float(phrase_gap_beats)) * beat_sec
    simplicity = min(5.0, max(0.0, float(simplicity)))

    indexed = sorted(enumerate(notes), key=lambda kv: (float(kv[1][0]), float(kv[1][1])))

    # Split into phrases whenever silence gap >= gap_sec
    phrases: List[List[Tuple[int, Tuple[float, float, float]]]] = []
    for orig_idx, note in indexed:
        if not phrases:
            phrases.append([(orig_idx, note)])
            continue
        prev_end = float(phrases[-1][-1][1][1])
        cur_start = float(note[0])
        if (cur_start - prev_end) >= gap_sec:
            phrases.append([(orig_idx, note)])
        else:
            phrases[-1].append((orig_idx, note))

    quantized_sorted: List[Tuple[int, Tuple[float, float, float]]] = []
    for phrase_items in phrases:
        phrase_notes = [n for _, n in phrase_items]
        q_phrase = _quantize_phrase_ticks(phrase_notes, beat_sec, simplicity, grid_div)
        for (orig_idx, _), qn in zip(phrase_items, q_phrase):
            quantized_sorted.append((orig_idx, qn))

    # Cross-phrase safety clamp: guarantee 0.0 <= out[i][0] < out[i][1] <= out[i+1][0]
    fixed_sorted: List[Tuple[int, Tuple[float, float, float]]] = []
    for orig_idx, (s, e, p) in quantized_sorted:
        ns = max(0.0, float(s))
        ne = max(ns + 1e-3, float(e))
        if fixed_sorted and ns < fixed_sorted[-1][1][1]:
            prev_idx, (ps, _pe, pp) = fixed_sorted[-1]
            if ns > ps + 1e-3:
                fixed_sorted[-1] = (prev_idx, (ps, ns, pp))
            else:
                ns = fixed_sorted[-1][1][1]
                ne = max(ns + 1e-3, ne)
        fixed_sorted.append((orig_idx, (ns, ne, p)))

    out: List[Optional[Tuple[float, float, float]]] = [None] * len(notes)
    for orig_idx, qn in fixed_sorted:
        out[orig_idx] = qn
    return out  # type: ignore[return-value]

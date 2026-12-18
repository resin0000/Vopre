"""
歌聲合成器專案匯出模組：OpenUtau (.ustx)、Synthesizer V (.svp)、Vocaloid (.vsqx)。

Adapted from Vocal2Midi (https://github.com/Xiantaidu/Vocal2Midi),
Copyright 2026 Xiantaidu, licensed under the Apache License, Version 2.0.
Extended for Vopre to:
- Reuse Vopre's existing 10 ms TorchFCPE/SwiftF0 F0Curve (zero RMVPE download)
- Export multi-voice backing harmony tracks into .ustx and .svp alongside Main_Vocal
- Read standard SMF lyric meta-events from MIDI files when available
- Have zero hard dependency on external G2P dictionaries during VSQX export
"""
import json
import math
import os
import uuid
from dataclasses import dataclass

import mido
import numpy as np
import pretty_midi
import yaml

# ---------------------------------------------------------------------------
# Constants
# ---------------------------------------------------------------------------
PPQ = 480
USTX_VERSION = "0.7"
USTX_CURVE_INTERVAL = 5
_USTX_LYRIC_ALIASES = {"-": "+~"}
_USTX_TRACK_COLORS = ("Blue", "Green", "Orange", "Purple", "Pink")

_SVP_TICK_RATE = 1_470_000  # 705,600,000 blicks per quarter / 480 ticks
_SVP_PITCH_RANGE = 1200
_SVP_BASE_TRANSITION_MAX_GAP = 0.01
_SVP_TRANSITION_HALF_WIDTH_FLOOR = 1.0 / 256.0
_SVP_TRANSITION_EDGE_RESIDUAL_CENTS = 1.0
_SVP_TRACK_COLORS = ("ff7db235", "ff4b9cd3", "ffe07a5f", "ff9b72cf", "ff3bb273")
_SVP_LANGUAGE_PRESETS = {
    "zh": ("mandarin", "xsampa"),
    "ja": ("japanese", "romaji"),
    "en": ("english", "arpabet"),
    "yue": ("cantonese", "xsampa"),
}

_VSQX_PITCH_MAX = 8191
_VSQX_DEFAULT_PBS = 2
_VSQX_MIN_SECTION_BREAK = 480
_VSQX_TICK_STEP = 5
_VSQX_NOTE_PITCH_LEAD_IN = 40


@dataclass
class _ExportNote:
    start: float
    end: float
    pitch: int
    velocity: int = 100
    lyric: str = ""


@dataclass
class _PitchPoint:
    x: int
    y: int


def _to_ticks(seconds: float, bpm: float) -> int:
    return int(round(max(0.0, float(seconds)) * float(bpm) * 8.0))


def _sanitize_cdata(text: str) -> str:
    return str(text or "").replace("]]>", "]] >")


def _read_utf8_midi_lyrics(mid_path):
    """用 UTF-8 編碼從 SMF 讀取 [(time_sec, text)]，確保中日文歌詞不因 latin-1 遺失。"""
    try:
        mid = mido.MidiFile(mid_path, charset="utf8")
    except Exception:
        try:
            mid = mido.MidiFile(mid_path, charset="latin1")
        except Exception:
            return []
    out = []
    t_sec = 0.0
    for msg in mid:
        t_sec += float(msg.time)
        if msg.type == "lyrics":
            txt = str(getattr(msg, "text", "") or "").strip()
            if txt:
                out.append((t_sec, txt))
    return out


def _load_midi_tracks(mid_path, lyrics_override=None):
    """
    從 MIDI 讀取各軌音符，回傳 [(track_name, list[_ExportNote])]。
    若 MIDI 含有標準 SMF lyric meta-events，依最接近起音時間掛回第一軌（主唱）；
    若傳入 lyrics_override，則優先覆寫第一軌音符歌詞。
    """
    if not mid_path or not os.path.exists(mid_path):
        return []
    pm = pretty_midi.PrettyMIDI(mid_path)
    midi_lyrics = _read_utf8_midi_lyrics(mid_path)

    tracks = []
    for t_idx, inst in enumerate(pm.instruments):
        raw_notes = sorted(
            (n for n in inst.notes if math.isfinite(n.start) and math.isfinite(n.end) and n.end > n.start),
            key=lambda n: (n.start, n.end),
        )
        if not raw_notes:
            continue
        notes = [
            _ExportNote(
                start=float(n.start),
                end=float(n.end),
                pitch=int(np.clip(round(n.pitch), 0, 127)),
                velocity=int(np.clip(round(n.velocity), 1, 127)),
                lyric="",
            )
            for n in raw_notes
        ]
        if t_idx == 0:
            if lyrics_override is not None:
                for n, lyr in zip(notes, lyrics_override):
                    n.lyric = "" if lyr is None else str(lyr)
            elif midi_lyrics:
                li = 0
                for n in notes:
                    while li + 1 < len(midi_lyrics) and midi_lyrics[li + 1][0] <= n.start + 0.03:
                        li += 1
                    if li < len(midi_lyrics) and abs(midi_lyrics[li][0] - n.start) <= 0.05:
                        n.lyric = midi_lyrics[li][1]
                        li += 1
        name = (inst.name or "").strip() or (f"Track_{t_idx + 1}")
        tracks.append((name, notes))
    return tracks


# ---------------------------------------------------------------------------
# Shared pitch-curve smoothing (derived from Vocal2Midi ustx_api.py)
# ---------------------------------------------------------------------------
def _median_filter(values, radius=2):
    if not values:
        return []
    out = []
    n = len(values)
    for i in range(n):
        w = sorted(values[max(0, i - radius):min(n, i + radius + 1)])
        out.append(w[len(w) // 2])
    return out


def _adaptive_smooth(values, threshold_cents=75.0, blend=0.7):
    if len(values) <= 2:
        return list(values)
    out = list(values)
    for i in range(1, len(out) - 1):
        neighbor_avg = 0.5 * (out[i - 1] + out[i + 1])
        delta = out[i] - neighbor_avg
        if abs(delta) > threshold_cents:
            out[i] = int(round(out[i] - delta * blend))
    return out


def _fill_short_gaps(points, interval=USTX_CURVE_INTERVAL, max_gap_steps=12):
    if not points:
        return []
    expanded = [points[0]]
    for p in points[1:]:
        prev = expanded[-1]
        gap_steps = max(0, (p.x - prev.x) // interval - 1)
        if 0 < gap_steps <= max_gap_steps:
            for step in range(1, gap_steps + 1):
                ratio = step / (gap_steps + 1)
                expanded.append(_PitchPoint(
                    x=prev.x + step * interval,
                    y=int(round(prev.y + (p.y - prev.y) * ratio)),
                ))
        expanded.append(p)
    return expanded


def _append_smoothed_points(xs, ys, points, interval=USTX_CURVE_INTERVAL):
    if not points:
        return
    processed = _fill_short_gaps(points, interval=interval)
    smoothed = _adaptive_smooth(_median_filter([p.y for p in processed]))
    for i, p in enumerate(processed):
        if xs and xs[-1] == p.x:
            ys[-1] = smoothed[i]
        else:
            xs.append(p.x)
            ys.append(smoothed[i])


def _valid_f0(f0_curve):
    if f0_curve is None:
        return False
    mp = getattr(f0_curve, "midi_pitch", None)
    dt = getattr(f0_curve, "time_step_sec", 0.0)
    return mp is not None and len(mp) > 0 and math.isfinite(dt) and dt > 0.0


# ---------------------------------------------------------------------------
# 1. OpenUtau (.ustx)
# ---------------------------------------------------------------------------
def _build_ustx_pitd_curve(notes, f0_curve, bpm):
    if not notes or not _valid_f0(f0_curve):
        return [], []
    midi_pitch = f0_curve.midi_pitch
    voiced_mask = getattr(f0_curve, "voiced_mask", None)
    dt = float(f0_curve.time_step_sec)

    xs, ys = [], []
    pending = []
    pending_note_idx = -1
    note_idx = 0
    for i, mp in enumerate(midi_pitch):
        t = i * dt
        while note_idx + 1 < len(notes) and notes[note_idx].end <= t:
            note_idx += 1
        if note_idx >= len(notes):
            break
        note = notes[note_idx]
        if pending and pending_note_idx != note_idx:
            _append_smoothed_points(xs, ys, pending, interval=USTX_CURVE_INTERVAL)
            pending.clear()
            pending_note_idx = -1
        if not (note.start <= t < note.end):
            continue
        if voiced_mask is not None and (i >= len(voiced_mask) or not bool(voiced_mask[i])):
            continue
        if not np.isfinite(mp):
            continue

        dur = max(0.0, note.end - note.start)
        off = t - note.start
        edge_trim = min(0.025, dur * 0.15)
        if dur > edge_trim * 2 and (off < edge_trim or dur - off <= edge_trim):
            continue

        x = int(round(_to_ticks(t, bpm) / USTX_CURVE_INTERVAL) * USTX_CURVE_INTERVAL)
        y = int(round(np.clip((float(mp) - float(note.pitch)) * 100.0, -1200.0, 1200.0)))
        pending_note_idx = note_idx
        if pending and pending[-1].x == x:
            pending[-1] = _PitchPoint(x=x, y=y)
        else:
            pending.append(_PitchPoint(x=x, y=y))

    _append_smoothed_points(xs, ys, pending, interval=USTX_CURVE_INTERVAL)
    return xs, ys


def _ustx_default_expressions():
    return {
        "dyn": {"name": "dynamics", "abbr": "dyn", "type": "Curve", "min": -240, "max": 120, "default_value": 0, "is_flag": False, "flag": ""},
        "pitd": {"name": "pitch deviation", "abbr": "pitd", "type": "Curve", "min": -1200, "max": 1200, "default_value": 0, "is_flag": False, "flag": ""},
        "clr": {"name": "voice color", "abbr": "clr", "type": "Options", "min": 0, "max": -1, "default_value": 0, "is_flag": False, "options": []},
        "eng": {"name": "resampler engine", "abbr": "eng", "type": "Options", "min": 0, "max": 1, "default_value": 0, "is_flag": False, "options": ["", "worldline"]},
        "vel": {"name": "velocity", "abbr": "vel", "type": "Numerical", "min": 0, "max": 200, "default_value": 100, "is_flag": False, "flag": ""},
        "vol": {"name": "volume", "abbr": "vol", "type": "Numerical", "min": 0, "max": 200, "default_value": 100, "is_flag": False, "flag": ""},
        "atk": {"name": "attack", "abbr": "atk", "type": "Numerical", "min": 0, "max": 200, "default_value": 100, "is_flag": False, "flag": ""},
        "dec": {"name": "decay", "abbr": "dec", "type": "Numerical", "min": 0, "max": 100, "default_value": 0, "is_flag": False, "flag": ""},
        "gen": {"name": "gender", "abbr": "gen", "type": "Numerical", "min": -100, "max": 100, "default_value": 0, "is_flag": True, "flag": "g"},
        "genc": {"name": "gender (curve)", "abbr": "genc", "type": "Curve", "min": -100, "max": 100, "default_value": 0, "is_flag": False, "flag": ""},
        "bre": {"name": "breath", "abbr": "bre", "type": "Numerical", "min": 0, "max": 100, "default_value": 0, "is_flag": True, "flag": "B"},
        "brec": {"name": "breathiness (curve)", "abbr": "brec", "type": "Curve", "min": -100, "max": 100, "default_value": 0, "is_flag": False, "flag": ""},
        "lpf": {"name": "lowpass", "abbr": "lpf", "type": "Numerical", "min": 0, "max": 100, "default_value": 0, "is_flag": True, "flag": "H"},
        "norm": {"name": "normalize", "abbr": "norm", "type": "Numerical", "min": 0, "max": 100, "default_value": 86, "is_flag": True, "flag": "P"},
        "mod": {"name": "modulation", "abbr": "mod", "type": "Numerical", "min": 0, "max": 100, "default_value": 0, "is_flag": False, "flag": ""},
        "mod+": {"name": "modulation plus", "abbr": "mod+", "type": "Numerical", "min": 0, "max": 100, "default_value": 0, "is_flag": False, "flag": ""},
        "alt": {"name": "alternate", "abbr": "alt", "type": "Numerical", "min": 0, "max": 16, "default_value": 0, "is_flag": False, "flag": ""},
        "dir": {"name": "direct", "abbr": "dir", "type": "Options", "min": 0, "max": 1, "default_value": 0, "is_flag": False, "options": ["off", "on"]},
        "shft": {"name": "tone shift", "abbr": "shft", "type": "Numerical", "min": -36, "max": 36, "default_value": 0, "is_flag": False, "flag": ""},
        "shfc": {"name": "tone shift (curve)", "abbr": "shfc", "type": "Curve", "min": -1200, "max": 1200, "default_value": 0, "is_flag": False, "flag": ""},
        "tenc": {"name": "tension (curve)", "abbr": "tenc", "type": "Curve", "min": -100, "max": 100, "default_value": 0, "is_flag": False, "flag": ""},
        "voic": {"name": "voicing (curve)", "abbr": "voic", "type": "Curve", "min": 0, "max": 100, "default_value": 100, "is_flag": False, "flag": ""},
    }


def _make_ustx_notes(notes, bpm, default_lyric="a"):
    ustx_notes = []
    max_end_tick = 0
    for n in notes:
        pos = _to_ticks(n.start, bpm)
        end = _to_ticks(n.end, bpm)
        dur = max(10, end - pos)
        max_end_tick = max(max_end_tick, pos + dur)
        raw_lyr = (n.lyric or "").strip()
        lyric = _USTX_LYRIC_ALIASES.get(raw_lyr, raw_lyr) or default_lyric
        ustx_notes.append({
            "position": pos,
            "duration": dur,
            "tone": int(n.pitch),
            "lyric": lyric,
            "pitch": {
                "data": [
                    {"x": -40.0, "y": 0.0, "shape": "io"},
                    {"x": 15.0, "y": 0.0, "shape": "io"},
                ],
                "snap_first": True,
            },
            "vibrato": {
                "length": 0,
                "period": 175,
                "depth": 25,
                "in": 10,
                "out": 10,
                "shift": 0,
                "drift": 0,
                "vol_link": 0,
            },
            "phoneme_expressions": [],
            "phoneme_overrides": [],
        })
    return ustx_notes, max_end_tick


def export_ustx(
    song_title,
    out_ustx_path,
    main_mid_path,
    backing_mid_path=None,
    bpm=120.0,
    f0_curve=None,
    lyrics=None,
    default_lyric="a",
):
    """匯出 OpenUtau (.ustx) 專案檔，包含主唱音高曲線 (pitd) 與多軌和聲。"""
    main_tracks = _load_midi_tracks(main_mid_path, lyrics_override=lyrics)
    backing_tracks = _load_midi_tracks(backing_mid_path) if backing_mid_path else []
    all_tracks = []
    if main_tracks:
        all_tracks.append((main_tracks[0][0] or "Main_Vocal", main_tracks[0][1], True))
    for b_idx, (b_name, b_notes) in enumerate(backing_tracks):
        all_tracks.append((b_name or f"Backing_Voice_{b_idx + 1}", b_notes, False))
    if not all_tracks:
        return False

    tracks_yaml = []
    voice_parts = []
    for t_no, (t_name, notes, is_main) in enumerate(all_tracks):
        color = _USTX_TRACK_COLORS[t_no % len(_USTX_TRACK_COLORS)]
        tracks_yaml.append({
            "phonemizer": "OpenUtau.Core.DefaultPhonemizer",
            "renderer_settings": {},
            "track_name": t_name,
            "track_color": color,
            "mute": False,
            "solo": False,
            "volume": 0,
            "pan": 0,
            "track_expressions": [],
            "voice_color_names": [""],
        })
        ustx_notes, max_end_tick = _make_ustx_notes(notes, bpm, default_lyric=default_lyric)
        curves = []
        if is_main and _valid_f0(f0_curve):
            xs, ys = _build_ustx_pitd_curve(notes, f0_curve, bpm)
            if xs:
                curves.append({"abbr": "pitd", "xs": xs, "ys": ys})
        voice_parts.append({
            "duration": max(PPQ, max_end_tick),
            "name": t_name,
            "comment": "",
            "track_no": t_no,
            "position": 0,
            "notes": ustx_notes,
            "curves": curves,
        })

    project = {
        "name": str(song_title or os.path.splitext(os.path.basename(out_ustx_path))[0]),
        "comment": "Generated by Vopre",
        "output_dir": "Vocal",
        "cache_dir": "UCache",
        "ustx_version": USTX_VERSION,
        "resolution": PPQ,
        "bpm": float(bpm),
        "beat_per_bar": 4,
        "beat_unit": 4,
        "expressions": _ustx_default_expressions(),
        "exp_selectors": ["dyn", "pitd", "clr", "eng", "vel", "vol", "atk", "dec", "gen", "bre"],
        "exp_primary": 0,
        "exp_secondary": 1,
        "key": 0,
        "time_signatures": [{"bar_position": 0, "beat_per_bar": 4, "beat_unit": 4}],
        "tempos": [{"position": 0, "bpm": float(bpm)}],
        "tracks": tracks_yaml,
        "voice_parts": voice_parts,
        "wave_parts": [],
    }

    parent = os.path.dirname(os.path.abspath(out_ustx_path))
    if parent:
        os.makedirs(parent, exist_ok=True)
    with open(out_ustx_path, "w", encoding="utf-8") as f:
        yaml.safe_dump(project, f, allow_unicode=True, sort_keys=False)
    return True


# ---------------------------------------------------------------------------
# 2. Synthesizer V (.svp)
# ---------------------------------------------------------------------------
def _svp_uuid():
    return str(uuid.uuid4())


def _svp_position(seconds, bpm):
    return _to_ticks(seconds, bpm) * _SVP_TICK_RATE


def _svp_empty_curve():
    return {"mode": "linear", "points": []}


def _svp_pitch_transitions(notes, bpm):
    tick_rate = float(bpm) * 8.0
    transitions = []
    for left, right in zip(notes, notes[1:]):
        left_end = _to_ticks(left.end, bpm) / tick_rate
        right_start = _to_ticks(right.start, bpm) / tick_rate
        gap = right_start - left_end
        if left.pitch == right.pitch or gap > _SVP_BASE_TRANSITION_MAX_GAP:
            continue
        pitch_change_cents = (right.pitch - left.pitch) * 100
        center = 0.5 * (left_end + right_start)
        slope = 3.0 / (_SVP_TRANSITION_HALF_WIDTH_FLOOR * 2.0)
        margin = math.log(
            max(abs(pitch_change_cents) / _SVP_TRANSITION_EDGE_RESIDUAL_CENTS - 1.0, 1.0)
        ) / slope
        transitions.append({
            "start": center - margin,
            "end": center + margin,
            "center": center,
            "slope": slope,
            "left_pitch_cents": left.pitch * 100,
            "pitch_change_cents": pitch_change_cents,
        })
    return transitions


def _svp_baseline_pitch_cents(time_seconds, note_pitch, transitions):
    active = [tr for tr in transitions if tr["start"] <= time_seconds < tr["end"]]
    if not active:
        return note_pitch * 100.0

    def tr_val(tr, t):
        arg = tr["slope"] * (t - tr["center"])
        if arg >= 10.0:
            return tr["left_pitch_cents"] + tr["pitch_change_cents"]
        if arg <= -10.0:
            return tr["left_pitch_cents"]
        return tr["left_pitch_cents"] + tr["pitch_change_cents"] / (1.0 + math.exp(-arg))

    def tr_slope(tr, t):
        arg = tr["slope"] * (t - tr["center"])
        if arg >= 10.0 or arg <= -10.0:
            return 0.0
        exp_v = math.exp(-arg)
        return tr["pitch_change_cents"] * tr["slope"] * exp_v / (1.0 + exp_v) ** 2

    first, last = active[0], active[-1]
    if first is last:
        return tr_val(first, time_seconds)

    width = first["end"] - last["start"]
    if width <= 1e-9:
        return tr_val(first, time_seconds)
    bottom = tr_val(first, last["start"])
    top = tr_val(last, first["end"])
    ls = tr_slope(first, last["start"])
    rs = tr_slope(last, first["end"])
    off = time_seconds - last["start"]
    a = (2.0 * (bottom - top) + (ls + rs) * width) / (width ** 3)
    b = (3.0 * (top - bottom) - 2.0 * ls * width - rs * width) / (width ** 2)
    return a * (off ** 3) + b * (off ** 2) + ls * off + bottom


def _build_svp_pitch_curve(notes, f0_curve, bpm):
    if not notes or not _valid_f0(f0_curve):
        return []
    midi_pitch = f0_curve.midi_pitch
    voiced_mask = getattr(f0_curve, "voiced_mask", None)
    dt = float(f0_curve.time_step_sec)

    points_by_pos = {}
    transitions = _svp_pitch_transitions(notes, bpm)
    sec_per_tick = 1.0 / (float(bpm) * 8.0)
    max_fill_gap = 12 * 5 * sec_per_tick
    segments = []
    pending = []
    note_idx = 0
    prev_t = None
    prev_note_idx = None

    for i, mp in enumerate(midi_pitch):
        t = i * dt
        while note_idx + 1 < len(notes) and notes[note_idx].end <= t:
            note_idx += 1
        if note_idx >= len(notes):
            break
        note = notes[note_idx]
        if not (note.start <= t < note.end):
            continue
        if voiced_mask is not None and (i >= len(voiced_mask) or not bool(voiced_mask[i])):
            continue
        if not np.isfinite(mp):
            continue

        dur = note.end - note.start
        off = t - note.start
        edge_trim = min(0.025, dur * 0.15)
        if dur > edge_trim * 2 and (off < edge_trim or dur - off <= edge_trim):
            continue

        tick = _to_ticks(t, bpm)
        if pending and prev_t is not None and prev_note_idx is not None:
            note_gap = max(0.0, note.start - notes[prev_note_idx].end)
            if (t - prev_t) > max_fill_gap or (note_idx != prev_note_idx and note_gap > max_fill_gap):
                segments.append(pending)
                pending = []

        baseline_cents = _svp_baseline_pitch_cents(tick * sec_per_tick, note.pitch, transitions)
        cents = int(round(np.clip(float(mp) * 100.0 - baseline_cents, -_SVP_PITCH_RANGE, _SVP_PITCH_RANGE)))
        if pending and pending[-1].x == tick:
            pending[-1] = _PitchPoint(x=tick, y=cents)
        else:
            pending.append(_PitchPoint(x=tick, y=cents))
        prev_t = t
        prev_note_idx = note_idx

    if pending:
        segments.append(pending)

    for seg in segments:
        sx, sy = [], []
        _append_smoothed_points(sx, sy, seg, interval=USTX_CURVE_INTERVAL)
        if not sx:
            continue
        points_by_pos[max(0, sx[0] - 5) * _SVP_TICK_RATE] = 0
        for tick, cents in zip(sx, sy):
            points_by_pos[tick * _SVP_TICK_RATE] = cents
        points_by_pos[(sx[-1] + 5) * _SVP_TICK_RATE] = 0

    flat = []
    for pos, val in sorted(points_by_pos.items()):
        flat.append(pos)
        flat.append(val)
    return flat


def _make_svp_track(track_name, disp_order, notes, bpm, preset, pitch_points=None, default_lyric="la"):
    group_id = _svp_uuid()
    svp_notes = []
    for n in notes:
        onset = _svp_position(n.start, bpm)
        end = _svp_position(n.end, bpm)
        lyric = (n.lyric or "").strip() or default_lyric
        svp_notes.append({
            "onset": onset,
            "duration": max(1, end - onset),
            "lyrics": lyric,
            "phonemes": "",
            "pitch": int(n.pitch),
            "attributes": {},
            "musicalType": "singing",
            "uuid": _svp_uuid(),
        })
    empty_fields = {
        key: _svp_empty_curve()
        for key in (
            "breathiness", "gender", "loudness", "tension",
            "vibratoEnv", "voicing", "toneShift", "mouthOpening",
        )
    }
    parameters = {**empty_fields, "pitchDelta": {"mode": "linear", "points": list(pitch_points or [])}}
    return {
        "dispColor": _SVP_TRACK_COLORS[disp_order % len(_SVP_TRACK_COLORS)],
        "dispOrder": disp_order,
        "groups": [],
        "mainGroup": {
            "name": "main",
            "notes": svp_notes,
            "parameters": parameters,
            "uuid": group_id,
            "vocalModes": {},
            "pitchControls": [],
        },
        "mainRef": {
            "mute": False,
            "blickAbsoluteBegin": 0,
            "blickAbsoluteEnd": -1,
            "blickOffset": 0,
            "pitchOffset": 0,
            "database": {
                "name": "",
                "language": preset[0],
                "phoneset": preset[1],
                "backendType": "",
            },
            "dictionary": "",
            "uuid": _svp_uuid(),
            "voice": {
                "tF0Left": 0.0,
                "tF0Right": 0.0,
                "dF0Left": 0.0,
                "dF0Right": 0.0,
                "tF0VbrStart": 0.25,
                "tF0VbrLeft": 0.2,
                "tF0VbrRight": 0.2,
                "dF0Vbr": 1.0,
                "fF0Vbr": 5.5,
                "vocalModeInherited": True,
                "vocalModePreset": "",
            },
            "groupID": group_id,
            "isInstrumental": False,
            "systemPitchDelta": _svp_empty_curve(),
        },
        "mixer": {
            "pan": 0.0,
            "mute": False,
            "solo": False,
            "display": True,
            "gainDecibel": 0.0,
        },
        "name": track_name,
        "renderEnabled": True,
    }


def export_svp(
    song_title,
    out_svp_path,
    main_mid_path,
    backing_mid_path=None,
    bpm=120.0,
    f0_curve=None,
    lyrics=None,
    language="ja",
    default_lyric="la",
):
    """匯出 Synthesizer V Studio (.svp) 專案檔，包含主唱 pitchDelta 與多軌和聲。"""
    if not math.isfinite(float(bpm)) or float(bpm) <= 0.0:
        raise ValueError("bpm must be a positive finite number")

    main_tracks = _load_midi_tracks(main_mid_path, lyrics_override=lyrics)
    backing_tracks = _load_midi_tracks(backing_mid_path) if backing_mid_path else []
    if not main_tracks and not backing_tracks:
        return False

    preset = _SVP_LANGUAGE_PRESETS.get(str(language or "ja").strip().lower(), _SVP_LANGUAGE_PRESETS["ja"])
    svp_tracks = []
    if main_tracks:
        m_name, m_notes = main_tracks[0]
        pitch_pts = _build_svp_pitch_curve(m_notes, f0_curve, bpm) if _valid_f0(f0_curve) else []
        svp_tracks.append(_make_svp_track(
            m_name or "Main_Vocal", 0, m_notes, bpm, preset,
            pitch_points=pitch_pts, default_lyric=default_lyric,
        ))
    for idx, (b_name, b_notes) in enumerate(backing_tracks, start=len(svp_tracks)):
        svp_tracks.append(_make_svp_track(
            b_name or f"Backing_Voice_{idx}", idx, b_notes, bpm, preset,
            pitch_points=[], default_lyric=default_lyric,
        ))

    stem = str(song_title or os.path.splitext(os.path.basename(out_svp_path))[0])
    project = {
        "library": [],
        "renderConfig": {
            "aspirationFormat": "noAspiration",
            "bitDepth": 16,
            "destination": "./",
            "filename": stem,
            "numChannels": 1,
            "sampleRate": 44100,
            "exportMixDown": True,
            "exportPitch": False,
            "bypassPan": False,
            "bypassGain": False,
            "bypassEffects": False,
        },
        "instantModeEnabled": False,
        "time": {
            "meter": [{"index": 0, "denominator": 4, "numerator": 4}],
            "tempo": [{"bpm": float(bpm), "position": 0}],
        },
        "tracks": svp_tracks,
        "version": 100,
        "uuid": _svp_uuid(),
    }

    parent = os.path.dirname(os.path.abspath(out_svp_path))
    if parent:
        os.makedirs(parent, exist_ok=True)
    with open(out_svp_path, "w", encoding="utf-8") as f:
        json.dump(project, f, ensure_ascii=False, separators=(",", ":"))
    return True


# ---------------------------------------------------------------------------
# 3. Vocaloid (.vsqx)
# ---------------------------------------------------------------------------
def _vsqx_lyric(value, default_lyric="a"):
    text = (value or "").strip()
    if not text:
        return default_lyric
    if text in ("-", "+~"):
        return "-"
    # Without optional G2P, fall back safely when text is raw CJK Hanzi
    if any(0x4E00 <= ord(ch) <= 0x9FFF for ch in text):
        return default_lyric
    token = text.split()[0]
    return _sanitize_cdata(token) if token else default_lyric


def _build_vsqx_pitch_events(notes, f0_curve, bpm):
    if not notes or not _valid_f0(f0_curve):
        return []
    midi_pitch = f0_curve.midi_pitch
    voiced_mask = getattr(f0_curve, "voiced_mask", None)
    dt = float(f0_curve.time_step_sec)

    xs, ys = [], []
    pending = []
    pending_ni = -1
    ni = 0

    def flush():
        if not pending:
            return
        lx, ly = [], []
        _append_smoothed_points(lx, ly, pending, interval=_VSQX_TICK_STEP)
        for x, y in zip(lx, ly):
            if xs and xs[-1] == x:
                ys[-1] = y
            else:
                xs.append(x)
                ys.append(y)

    for i, mp in enumerate(midi_pitch):
        t = i * dt
        while ni + 1 < len(notes) and notes[ni].end <= t:
            ni += 1
        if ni >= len(notes):
            break
        n = notes[ni]
        if pending and pending_ni != ni:
            flush()
            pending.clear()
            pending_ni = -1
        if not (n.start <= t < n.end):
            continue
        if voiced_mask is not None and (i >= len(voiced_mask) or not bool(voiced_mask[i])):
            continue
        if not np.isfinite(mp):
            continue
        dur = max(0.0, n.end - n.start)
        off = t - n.start
        et = min(0.025, dur * 0.15)
        if dur > et * 2 and (off < et or dur - off <= et):
            continue
        x = int(round(_to_ticks(t, bpm) / _VSQX_TICK_STEP) * _VSQX_TICK_STEP)
        y = int(round(np.clip((float(mp) - n.pitch) * 100.0, -1200.0, 1200.0)))
        pending_ni = ni
        if pending and pending[-1].x == x:
            pending[-1] = _PitchPoint(x=x, y=y)
        else:
            pending.append(_PitchPoint(x=x, y=y))
    flush()
    if not xs:
        return []

    first_note_tick = _to_ticks(notes[0].start, bpm)
    last_note_tick = max(_to_ticks(n.end, bpm) for n in notes)
    leading_zeros = {
        max(0, ((first_note_tick - _VSQX_NOTE_PITCH_LEAD_IN) // _VSQX_TICK_STEP) * _VSQX_TICK_STEP),
        max(0, xs[0] - _VSQX_TICK_STEP),
    }
    for tick in sorted((t for t in leading_zeros if t < xs[0]), reverse=True):
        xs.insert(0, tick)
        ys.insert(0, 0)
    for tick in sorted(t for t in (xs[-1] + _VSQX_TICK_STEP, last_note_tick) if t > xs[-1]):
        xs.append(tick)
        ys.append(0)

    sections = []
    for idx in range(len(xs)):
        if not sections or (xs[idx] - xs[idx - 1]) >= _VSQX_MIN_SECTION_BREAK:
            sections.append([])
        sections[-1].append((xs[idx], ys[idx]))

    events = []
    for sec in sections:
        max_abs = max(abs(v) for _, v in sec)
        pbs = max(_VSQX_DEFAULT_PBS, int(math.ceil(max_abs / 100.0)))
        if pbs > _VSQX_DEFAULT_PBS:
            events.append(("S", sec[0][0], pbs))
        for tick, cents in sec:
            pit = int(round(cents * _VSQX_PITCH_MAX / (pbs * 100.0)))
            pit = max(-_VSQX_PITCH_MAX, min(_VSQX_PITCH_MAX, pit))
            events.append(("P", tick, pit))
        if pbs > _VSQX_DEFAULT_PBS:
            events.append(("S", sec[-1][0] + _VSQX_MIN_SECTION_BREAK // 2, _VSQX_DEFAULT_PBS))
    return events


def export_vsqx(
    song_title,
    out_vsqx_path,
    main_mid_path,
    bpm=120.0,
    f0_curve=None,
    lyrics=None,
    default_lyric="a",
):
    """匯出 Vocaloid 4 (.vsqx) 專案檔，包含主唱音符與平滑後的 PIT / PBS 音高彎音事件。"""
    main_tracks = _load_midi_tracks(main_mid_path, lyrics_override=lyrics)
    if not main_tracks:
        return False
    _t_name, notes = main_tracks[0]
    if not notes:
        return False

    end_tick = max((_to_ticks(n.end, bpm) for n in notes), default=PPQ)
    pitch_events = _build_vsqx_pitch_events(notes, f0_curve, bpm) if _valid_f0(f0_curve) else []
    safe_title = _sanitize_cdata(song_title or os.path.splitext(os.path.basename(out_vsqx_path))[0])

    lines = [
        '<?xml version="1.0" encoding="UTF-8" standalone="no"?>',
        '<vsq4 xmlns="http://www.yamaha.co.jp/vocaloid/schema/vsq4/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="http://www.yamaha.co.jp/vocaloid/schema/vsq4/ vsq4.xsd">',
        "\t<vender><![CDATA[Yamaha corporation]]></vender>",
        "\t<version><![CDATA[4.0.0.3]]></version>",
        "\t<vVoiceTable>",
        "\t\t<vVoice>",
        "\t\t\t<bs>0</bs>",
        "\t\t\t<pc>0</pc>",
        "\t\t\t<id><![CDATA[BCXDC6CZLSZHZCB4]]></id>",
        "\t\t\t<name><![CDATA[VY2V3]]></name>",
        "\t\t\t<vPrm>",
        "\t\t\t\t<bre>0</bre>",
        "\t\t\t\t<bri>0</bri>",
        "\t\t\t\t<cle>0</cle>",
        "\t\t\t\t<gen>0</gen>",
        "\t\t\t\t<ope>0</ope>",
        "\t\t\t</vPrm>",
        "\t\t</vVoice>",
        "\t</vVoiceTable>",
        "\t<mixer>",
        "\t\t<masterUnit><oDev>0</oDev><rLvl>0</rLvl><vol>0</vol></masterUnit>",
        "\t\t<vsUnit><tNo>0</tNo><iGin>0</iGin><sLvl>-898</sLvl><sEnable>0</sEnable><m>0</m><s>0</s><pan>64</pan><vol>0</vol></vsUnit>",
        "\t\t<monoUnit><iGin>0</iGin><sLvl>-898</sLvl><sEnable>0</sEnable><m>0</m><s>0</s><pan>64</pan><vol>0</vol></monoUnit>",
        "\t\t<stUnit><iGin>0</iGin><m>0</m><s>0</s><vol>-129</vol></stUnit>",
        "\t</mixer>",
        "\t<masterTrack>",
        f"\t\t<seqName><![CDATA[{safe_title}]]></seqName>",
        "\t\t<comment><![CDATA[Generated by Vopre]]></comment>",
        f"\t\t<resolution>{PPQ}</resolution>",
        "\t\t<preMeasure>1</preMeasure>",
        "\t\t<timeSig><m>0</m><nu>4</nu><de>4</de></timeSig>",
        f"\t\t<tempo><t>0</t><v>{int(round(float(bpm) * 100.0))}</v></tempo>",
        "\t</masterTrack>",
        "\t<vsTrack>",
        "\t\t<tNo>0</tNo>",
        "\t\t<name><![CDATA[Main_Vocal]]></name>",
        "\t\t<comment><![CDATA[Track]]></comment>",
        "\t\t<vsPart>",
        f"\t\t\t<t>{PPQ * 4}</t>",
        f"\t\t\t<playTime>{max(PPQ, end_tick)}</playTime>",
        f"\t\t\t<name><![CDATA[{safe_title}]]></name>",
        "\t\t\t<comment><![CDATA[New Musical Part]]></comment>",
        "\t\t\t<sPlug>",
        "\t\t\t\t<id><![CDATA[ACA9C502-A04B-42b5-B2EB-5CEA36D16FCE]]></id>",
        "\t\t\t\t<name><![CDATA[VOCALOID2 Compatible Style]]></name>",
        "\t\t\t\t<version><![CDATA[3.0.0.1]]></version>",
        "\t\t\t</sPlug>",
        "\t\t\t<pStyle>",
        '\t\t\t\t<v id="accent">50</v><v id="bendDep">8</v><v id="bendLen">0</v><v id="decay">50</v><v id="fallPort">0</v><v id="opening">127</v><v id="risePort">0</v>',
        "\t\t\t</pStyle>",
        "\t\t\t<singer><t>0</t><bs>0</bs><pc>0</pc></singer>",
    ]

    for kind in ("S", "P"):
        for k, tick, val in pitch_events:
            if k == kind:
                lines.append(f'\t\t\t<cc><t>{tick}</t><v id="{kind}">{val}</v></cc>')

    for n in notes:
        t_tick = _to_ticks(n.start, bpm)
        dur = max(1, _to_ticks(n.end, bpm) - t_tick)
        lyr = _vsqx_lyric(n.lyric, default_lyric=default_lyric)
        vel = int(np.clip(n.velocity, 1, 127))
        lines.append("\t\t\t<note>")
        lines.append(f"\t\t\t\t<t>{t_tick}</t>")
        lines.append(f"\t\t\t\t<dur>{dur}</dur>")
        lines.append(f"\t\t\t\t<n>{int(n.pitch)}</n>")
        lines.append(f"\t\t\t\t<v>{vel}</v>")
        lines.append(f"\t\t\t\t<y><![CDATA[{lyr}]]></y>")
        lines.append("\t\t\t\t<p><![CDATA[a]]></p>")
        lines.append("\t\t\t\t<nStyle>")
        lines.append('\t\t\t\t\t<v id="accent">50</v><v id="bendDep">0</v><v id="bendLen">0</v><v id="decay">50</v><v id="fallPort">0</v><v id="opening">127</v><v id="risePort">0</v><v id="vibLen">0</v><v id="vibType">0</v>')
        lines.append("\t\t\t\t</nStyle>")
        lines.append("\t\t\t</note>")

    lines.extend([
        "\t\t\t<plane>0</plane>",
        "\t\t</vsPart>",
        "\t</vsTrack>",
        "\t<monoTrack></monoTrack>",
        "\t<stTrack></stTrack>",
        "\t<aux>",
        "\t\t<id><![CDATA[AUX_VST_HOST_CHUNK_INFO]]></id>",
        "\t\t<content><![CDATA[VlNDSwAAAAADAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=]]></content>",
        "\t</aux>",
        "</vsq4>",
    ])

    parent = os.path.dirname(os.path.abspath(out_vsqx_path))
    if parent:
        os.makedirs(parent, exist_ok=True)
    with open(out_vsqx_path, "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    return True

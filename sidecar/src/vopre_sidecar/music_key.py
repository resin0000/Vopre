"""
調性判斷：比對伴奏色度與主唱音符分布，找出最像的 24 大小調之一。

KeyInfo 同時提供：
- label：顯示用文字（例如 "A Minor (小調)"）
- scale_pitch_classes：調內 7 個音級（主唱轉譜在兩個半音間猶豫時優先選調內音）
- fifths：五度圈位置（MusicXML 調號用，負數 = 降記號調）
"""
import os
import re
from dataclasses import dataclass

import numpy as np
import pretty_midi

from .i18n import tr

PITCH_NAMES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"]

# 兩組模板取平均：Krumhansl-Kessler 與一組較平滑的流行樂模板
_KEY_TEMPLATES = {
    True: (   # 大調
        [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88],
        [5.0, 2.0, 3.5, 2.0, 4.5, 4.0, 2.0, 4.5, 2.0, 3.5, 1.5, 4.0],
    ),
    False: (  # 小調
        [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17],
        [5.0, 2.0, 3.5, 4.5, 2.0, 4.0, 2.0, 4.5, 3.5, 2.0, 1.5, 4.0],
    ),
}
_MAJOR_STEPS = (0, 2, 4, 5, 7, 9, 11)
_MINOR_STEPS = (0, 2, 3, 5, 7, 8, 10)  # 自然小調


@dataclass(frozen=True)
class KeyInfo:
    tonic: int = None       # 0 = C … 11 = B；None = 無法判斷
    is_major: bool = True

    @property
    def known(self):
        return self.tonic is not None

    @property
    def label(self):
        if not self.known:
            return "Unknown"
        return f"{PITCH_NAMES[self.tonic]} {tr('key.major' if self.is_major else 'key.minor')}"

    @property
    def code(self):
        """不分語言的寫法（例如 "A minor"），存進標記檔用；None = 無法判斷。讀回來用 parse_key。"""
        return f"{PITCH_NAMES[self.tonic]} {'major' if self.is_major else 'minor'}" if self.known else None

    @property
    def scale_pitch_classes(self):
        if not self.known:
            return None
        steps = _MAJOR_STEPS if self.is_major else _MINOR_STEPS
        return frozenset((self.tonic + s) % 12 for s in steps)

    @property
    def fifths(self):
        """五度圈位置：C 大調 = 0、G 大調 = 1、F 大調 = -1；小調以關係大調計算。"""
        if not self.known:
            return 0
        major_tonic = self.tonic if self.is_major else (self.tonic + 3) % 12
        fifths = (major_tonic * 7) % 12   # C=0, G=1, D=2 … F=11
        return fifths - 12 if fifths > 6 else fifths  # 偏好降記號寫法：F#/Gb 取 6，Db 取 -5


def parse_key(text):
    """KeyInfo.code 或任何語言的 label（以前的 meta.json 記的是 label）→ KeyInfo；看不懂時回傳 None。"""
    match = re.match(r"([A-G]#?) (major|minor)\b", text, re.IGNORECASE) if isinstance(text, str) else None
    if match is None or match[1].upper() not in PITCH_NAMES:
        return None
    return KeyInfo(PITCH_NAMES.index(match[1].upper()), match[2].lower() == "major")


def _vocal_pitch_histogram(vocal_mid_path):
    hist = np.zeros(12)
    if vocal_mid_path and os.path.exists(vocal_mid_path):
        for inst in pretty_midi.PrettyMIDI(vocal_mid_path).instruments:
            for n in inst.notes:
                hist[n.pitch % 12] += min(n.end - n.start, 2.0)
    return hist


def _key_score(profile, key_info):
    templates = _KEY_TEMPLATES[key_info.is_major]
    return float(np.mean([
        np.corrcoef(profile, np.roll(template, key_info.tonic))[0, 1]
        for template in templates
    ]))


def estimate_key(inst_chroma, vocal_mid_path=None):
    """結合伴奏色度與（可選的）主唱 MIDI 音符分布判斷調性，回傳 KeyInfo。"""
    profiles = []
    if inst_chroma is not None:
        profiles.append(np.asarray(inst_chroma, dtype=float))
    profiles.append(_vocal_pitch_histogram(vocal_mid_path))
    profiles = [p for p in profiles if float(np.std(p)) > 1e-9]
    if not profiles:
        return KeyInfo()

    def score(key_info):
        return float(np.mean([_key_score(profile, key_info) for profile in profiles]))

    candidates = [
        (score(key_info), key_info)
        for tonic in range(12)
        for is_major in (True, False)
        for key_info in (KeyInfo(tonic, is_major),)
    ]
    _, best_key = max(candidates, key=lambda c: c[0])
    return best_key


def estimate_key_segments(
    chroma_blocks,
    global_key,
    block_sec=4.0,
    pad_sec=0.0,
    win_blocks=4,
    min_run_blocks=3,
    min_margin=0.12,
    min_score=0.55,
):
    """
    偵測歌曲中持續轉調的區段（例如最後副歌升半音／升全音），回傳 [(start_sec, end_sec, KeyInfo), ...]。
    只回傳音階與全曲主調不同的穩定區段；時間已加上 pad_sec 以對齊輸出音檔與 MIDI。
    """
    if not chroma_blocks or global_key is None or not global_key.known or len(chroma_blocks) < min_run_blocks:
        return []

    arr = np.asarray(chroma_blocks, dtype=float)
    n = len(arr)
    g_scale = global_key.scale_pitch_classes
    all_keys = [KeyInfo(t, is_major) for t in range(12) for is_major in (True, False)]
    half = win_blocks // 2

    labels = []
    for i in range(n):
        a = max(0, i - half)
        b = min(n, a + win_blocks)
        a = max(0, b - win_blocks)
        prof = np.mean(arr[a:b], axis=0)
        if float(np.std(prof)) <= 1e-9:
            labels.append(global_key)
            continue
        g_sc = _key_score(prof, global_key)
        best_sc, best_k = max(((_key_score(prof, k), k) for k in all_keys), key=lambda x: x[0])
        if (
            best_k.scale_pitch_classes != g_scale
            and best_sc >= min_score
            and best_sc >= g_sc + min_margin
        ):
            labels.append(best_k)
        else:
            labels.append(global_key)

    runs = []
    for i, k in enumerate(labels):
        if runs and runs[-1][2].scale_pitch_classes == k.scale_pitch_classes:
            runs[-1][1] = i + 1
        else:
            runs.append([i, i + 1, k])

    segments = []
    for a, b, k in runs:
        if k.scale_pitch_classes != g_scale and (b - a) >= min_run_blocks:
            segments.append((a * block_sec + pad_sec, b * block_sec + pad_sec, k))
    return segments


def format_key_modulations(segments):
    """將轉調區段格式化成易讀文字，例如 ['2:44–3:20 Eb Minor']。"""
    def mmss(sec):
        t = max(0, int(round(sec)))
        return f"{t // 60}:{t % 60:02d}"

    return [f"{mmss(s)}–{mmss(e)} {k.label.split(' (')[0]}" for s, e, k in (segments or [])]

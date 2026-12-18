"""
調性判斷：比對伴奏色度與主唱音符分布，找出最像的 24 大小調之一。

KeyInfo 同時提供：
- label：顯示用文字（例如 "A Minor (小調)"）
- scale_pitch_classes：調內 7 個音級（主唱轉譜在兩個半音間猶豫時優先選調內音）
- fifths：五度圈位置（MusicXML 調號用，負數 = 降記號調）
"""
import os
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
        return f"{PITCH_NAMES[self.tonic]} {tr('Major (大調)' if self.is_major else 'Minor (小調)')}"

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


def _vocal_pitch_histogram(vocal_mid_path):
    hist = np.zeros(12)
    if vocal_mid_path and os.path.exists(vocal_mid_path):
        for inst in pretty_midi.PrettyMIDI(vocal_mid_path).instruments:
            for n in inst.notes:
                hist[n.pitch % 12] += min(n.end - n.start, 2.0)
    return hist


def estimate_key(inst_chroma, vocal_mid_path=None):
    """結合伴奏色度與（可選的）主唱 MIDI 音符分布判斷調性，回傳 KeyInfo。"""
    profiles = []
    if inst_chroma is not None:
        profiles.append(np.asarray(inst_chroma, dtype=float))
    profiles.append(_vocal_pitch_histogram(vocal_mid_path))
    profiles = [p for p in profiles if float(np.std(p)) > 1e-9]
    if not profiles:
        return KeyInfo()

    def score(tonic, templates):
        return float(np.mean([
            np.corrcoef(profile, np.roll(template, tonic))[0, 1]
            for profile in profiles
            for template in templates
        ]))

    candidates = [
        (score(tonic, templates), KeyInfo(tonic, is_major))
        for tonic in range(12)
        for is_major, templates in _KEY_TEMPLATES.items()
    ]
    _, best_key = max(candidates, key=lambda c: c[0])
    return best_key

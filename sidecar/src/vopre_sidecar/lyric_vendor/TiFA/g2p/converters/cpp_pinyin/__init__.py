"""Faithful port of cpp-pinyin G2P engine.

This subpackage is NOT auto-discovered by ``g2p/converters/__init__.py``.
``chinese.py`` and ``vopre_sidecar.lyric_reference`` import ``PinyinEngine``
directly. Only the Mandarin dictionaries are bundled (``dicts/mandarin``).
"""

from .engine import PinyinEngine
from .tones import apply_tone, STYLE_TONE3, STYLE_NORMAL, STYLE_TONE2, STYLE_FIRST_LETTER, STYLE_BOPOMOFO

__all__ = [
    "PinyinEngine",
    "apply_tone",
    "STYLE_TONE3",
    "STYLE_NORMAL",
    "STYLE_TONE2",
    "STYLE_FIRST_LETTER",
    "STYLE_BOPOMOFO",
]

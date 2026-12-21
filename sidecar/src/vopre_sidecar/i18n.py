"""
Language of the text the sidecar writes (Song Info, result summary, error messages).

The strings live in locales/messages.yml, in the same layout as the app's rust-i18n files
(`key: {zh-TW: ..., en: ..., ja: ...}`). Code calls tr("summary.key", value=...); a key missing in
the current language falls back to zh-TW, then to the key itself. UI text belongs to the app.
The language comes from initialize / set_language; until then the system language is used.
"""

import locale
import os
import sys
from contextlib import contextmanager
from contextvars import ContextVar
from functools import lru_cache
from importlib import resources

LANGUAGES = {
    "zhtw": "繁體中文",
    "zhcn": "简体中文",
    "en": "English",
    "ja": "日本語",
    "ko": "한국어",
}
# Wire code → locale in messages.yml
LOCALES = {
    "zhtw": "zh-TW",
    "zhcn": "zh-CN",
    "en": "en",
    "ja": "ja",
    "ko": "ko",
}
FALLBACK_LOCALE = "zh-TW"
_current = None
# Set by using(): text for one language without switching the session (and other threads) over.
_override: ContextVar[str | None] = ContextVar("vopre_language_override", default=None)


def _system_language():
    try:
        if sys.platform == "win32":
            import ctypes

            code = locale.windows_locale.get(ctypes.windll.kernel32.GetUserDefaultUILanguage(), "")
        else:
            code = os.environ.get("LANG") or locale.getlocale()[0] or ""
    except Exception:
        return "zhtw"
    low = code.lower().replace("_", "-")
    if low.startswith(("zh-cn", "zh-hans", "zh-sg")):
        return "zhcn"
    if low.startswith("zh"):
        return "zhtw"
    if low.startswith("ja"):
        return "ja"
    if low.startswith("ko"):
        return "ko"
    return "en"


def language():
    """The current language code (zhtw, zhcn, en, ja, ko)."""
    global _current
    override = _override.get()
    if override is not None:
        return override
    if _current is None:
        _current = _system_language()
    return _current


def set_language(code):
    """Switch language; returns False for an unknown code."""
    global _current
    if code not in LANGUAGES:
        return False
    _current = code
    return True


@contextmanager
def using(code):
    """tr() in `code` inside the block, for this thread only (the session language is untouched)."""
    if code not in LANGUAGES:
        raise ValueError(f"unknown language {code!r}")
    token = _override.set(code)
    try:
        yield
    finally:
        _override.reset(token)


def in_each_language(render):
    """{code: render()} for every language, e.g. a summary the app can show in whichever it uses."""
    out = {}
    for code in LANGUAGES:
        with using(code):
            out[code] = render()
    return out


@lru_cache(maxsize=1)
def messages() -> dict[str, dict[str, str]]:
    """{key: {locale: text}} from locales/messages.yml."""
    import yaml

    text = resources.files(__package__).joinpath("locales").joinpath("messages.yml").read_text(encoding="utf-8")
    data = yaml.safe_load(text)
    data.pop("_version", None)
    return data


def tr(key, **values):
    """The text for `key` in the current language, with {name} placeholders filled from values."""
    entry = messages().get(key) or {}
    text = entry.get(LOCALES[language()]) or entry.get(FALLBACK_LOCALE) or key
    return text.format(**values) if values else text

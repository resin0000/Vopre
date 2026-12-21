"""locales/messages.yml: complete, consistent, and covering every key the code asks for."""

import re
import string
from pathlib import Path

import pytest

from vopre_sidecar import i18n

SRC = Path(i18n.__file__).parent
LOCALES = set(i18n.LOCALES.values())


@pytest.fixture(autouse=True)
def _restore_language():
    before = i18n.language()
    yield
    i18n.set_language(before)


def _fields(text):
    return sorted(name for _, name, _, _ in string.Formatter().parse(text) if name)


def test_yaml_layout_matches_rust_i18n_v2():
    raw = (SRC / "locales" / "messages.yml").read_text(encoding="utf-8")
    assert re.search(r"^_version: 2$", raw, re.M)
    assert i18n.messages(), "no messages loaded"


def test_every_key_has_all_locales_with_the_same_placeholders():
    for key, entry in i18n.messages().items():
        assert set(entry) == LOCALES, key
        assert all(isinstance(text, str) and text for text in entry.values()), key
        assert len({tuple(_fields(text)) for text in entry.values()}) == 1, key


def test_every_key_in_the_code_exists():
    """Literal keys passed to tr(), plus keys handed to tr() through a variable (badges, file labels)."""
    used = set()
    for path in SRC.glob("*.py"):
        code = path.read_text(encoding="utf-8")
        used |= set(re.findall(r"""\btr\(\s*["']([\w.]+)["']""", code))
        used |= set(re.findall(r"""["']((?:badge|info\.file|key)\.[\w.]+)["']""", code))
    assert used, "found no tr() calls"
    assert used <= set(i18n.messages()), sorted(used - set(i18n.messages()))


def test_no_unused_keys():
    code = "\n".join(p.read_text(encoding="utf-8") for p in SRC.glob("*.py"))
    unused = [key for key in i18n.messages() if f'"{key}"' not in code and f"'{key}'" not in code]
    assert not unused, unused


def test_tr_languages_placeholders_and_fallbacks():
    i18n.set_language("en")
    assert i18n.tr("summary.key", value="A Minor") == "- **Key**: A Minor"
    i18n.set_language("ja")
    assert i18n.tr("summary.key", value="A") == "- **キー**：A"
    i18n.set_language("zhtw")
    assert i18n.tr("summary.key", value="A") == "- **調性**：A"
    i18n.set_language("zhcn")
    assert i18n.tr("summary.key", value="A") == "- **调性**：A"
    i18n.set_language("ko")
    assert i18n.tr("summary.key", value="A") == "- **조성**: A"
    assert i18n.tr("no.such.key") == "no.such.key"


def test_missing_locale_falls_back_to_zh_tw(monkeypatch):
    monkeypatch.setitem(i18n.messages(), "only.chinese", {"zh-TW": "只有中文 {n}"})
    i18n.set_language("en")
    assert i18n.tr("only.chinese", n=1) == "只有中文 1"


def test_set_language_rejects_unknown_codes():
    assert not i18n.set_language("zh-TW")
    assert i18n.set_language("ja") and i18n.language() == "ja"


def test_using_switches_only_inside_the_block():
    i18n.set_language("zhtw")
    with i18n.using("en"):
        assert i18n.tr("badge.done") == "Done"
    assert i18n.language() == "zhtw"
    assert i18n.in_each_language(lambda: i18n.tr("badge.done")) == {
        "zhtw": "完成",
        "zhcn": "完成",
        "en": "Done",
        "ja": "完了",
        "ko": "완료",
    }
    with pytest.raises(ValueError):
        with i18n.using("zh-TW"):
            pass

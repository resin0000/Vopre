"""Picking the vocal and the other output from what audio-separator wrote (file names only)."""

import os

import pytest

from vopre_sidecar import audio_sep, i18n
from vopre_sidecar.user_errors import UserError


def _names(stems, base="source", model="model"):
    return [f"{base}_({stem})_{model}.wav" for stem in stems]


@pytest.mark.parametrize(
    ("stems", "vocal", "other"),
    [
        (["Instrumental", "Vocals"], "Vocals", "Instrumental"),  # MDX/VR order: secondary first
        (["Vocals", "Other"], "Vocals", "Other"),  # Kim Mel-RoFormer and fine-tunes
        (["No Vocals", "Vocals"], "Vocals", "No Vocals"),
        (["vocals", "instrumental"], "vocals", "instrumental"),
    ],
)
def test_step1_picks_vocals_and_the_rest(tmp_path, stems, vocal, other):
    got = audio_sep._pick_output(_names(stems), str(tmp_path), "vocals", "m.onnx")
    assert got == (
        os.path.join(str(tmp_path), f"source_({vocal})_model.wav"),
        os.path.join(str(tmp_path), f"source_({other})_model.wav"),
    )


@pytest.mark.parametrize(
    ("stems", "lead", "backing"),
    [
        (["Instrumental", "Vocals"], "Vocals", "Instrumental"),  # UVR_MDXNET_KARA_2, VR karaoke / BVE
        (["Vocals", "Instrumental"], "Vocals", "Instrumental"),  # RoFormer karaoke yaml configs
        (["Lead Vocals", "Backing Vocals"], "Lead Vocals", "Backing Vocals"),
        (["karaoke", "Vocals"], "Vocals", "karaoke"),
    ],
)
def test_step2_picks_lead_and_backing(tmp_path, stems, lead, backing):
    files = [os.path.join(str(tmp_path), n) for n in _names(stems, base="total_vocals")]
    got = audio_sep._pick_output(files, str(tmp_path), "karaoke", "k.ckpt")
    assert [os.path.basename(p) for p in got] == [
        f"total_vocals_({lead})_model.wav",
        f"total_vocals_({backing})_model.wav",
    ]


@pytest.mark.parametrize(
    "stems",
    [
        ["Drums", "No Drums"],  # no vocal output
        ["Vocals"],  # only one output
        ["Vocals", "Drums", "Bass", "Other"],  # multi-stem
        [],
    ],
)
def test_unexpected_outputs_name_the_files(tmp_path, stems):
    before = i18n.language()
    i18n.set_language("en")
    try:
        with pytest.raises(UserError) as err:
            audio_sep._pick_output(_names(stems), str(tmp_path), "vocals", "odd.ckpt")
        message = str(err.value)
    finally:
        i18n.set_language(before)
    assert "odd.ckpt" in message and "expected" in message
    for name in _names(stems):
        assert name in message


def test_lead_tag_not_accepted_in_step1(tmp_path):
    with pytest.raises(UserError):
        audio_sep._pick_output(_names(["Lead Vocals", "Backing Vocals"]), str(tmp_path), "vocals", "m")


def test_js_runtimes_prefer_the_bundled_deno(monkeypatch):
    import sys
    import types

    fake = types.ModuleType("deno")
    fake.find_deno_bin = lambda: "C:/env/Scripts/deno.exe"
    monkeypatch.setitem(sys.modules, "deno", fake)
    monkeypatch.setattr(audio_sep.shutil, "which", lambda name: "C:/node/node.exe" if name == "node" else None)
    assert audio_sep._js_runtimes() == {
        "deno": {"path": "C:/env/Scripts/deno.exe"},
        "node": {"path": "C:/node/node.exe"},
    }


def test_js_runtimes_fall_back_to_the_system(monkeypatch):
    import sys

    monkeypatch.setitem(sys.modules, "deno", None)  # import deno -> ImportError
    monkeypatch.setattr(audio_sep.shutil, "which", lambda name: f"/usr/bin/{name}")
    assert audio_sep._js_runtimes() == {
        "deno": {"path": "/usr/bin/deno"},
        "node": {"path": "/usr/bin/node"},
    }


@pytest.mark.parametrize("title", ["", " ", ".", ".."])
def test_a_title_that_cannot_name_a_folder(title):
    assert audio_sep.sanitize_filename(title) == "Untitled_Song"


@pytest.mark.parametrize(
    ("title", "on_windows"),
    [("Mr. Wait . ..", "Mr. Wait"), ("...", "Untitled_Song"), (". .", "Untitled_Song"), (".hidden", ".hidden")],
)
def test_trailing_dots_are_dropped_only_on_windows(title, on_windows):
    assert audio_sep.sanitize_filename(title) == (on_windows if os.name == "nt" else title)

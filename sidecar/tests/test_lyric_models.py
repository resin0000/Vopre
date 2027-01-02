"""Fixes from the PR #2 review: lyric zip paths, numeric params, per-run MIDI in projects, localized summaries."""
import os
import zipfile

import pytest

from vopre_sidecar import lyric_pipeline
from vopre_sidecar.api import _number
from vopre_sidecar.rpc import InvalidParams


@pytest.mark.parametrize("member", ["../x.txt", "a/../../x.txt", "..\\..\\x.txt", "C:/x.txt", "/abs.txt", "dir/"])
def test_zip_members_outside_the_folder_are_skipped(tmp_path, member):
    assert lyric_pipeline._safe_member_path(str(tmp_path), member) is None


def test_zip_member_inside_the_folder_is_kept(tmp_path):
    dst = lyric_pipeline._safe_member_path(str(tmp_path), "model/sub\\config.json")
    assert dst == os.path.join(os.path.realpath(tmp_path), "model", "sub", "config.json")


def test_unpacking_ignores_escaping_members(tmp_path):
    zip_path = tmp_path / "romajiASR.zip"
    with zipfile.ZipFile(zip_path, "w") as zf:
        zf.writestr("..\\..\\evil.txt", "x")
        zf.writestr("model/ok.txt", "y")
    lyric_pipeline._ensure_unpacked(str(tmp_path), "lyric:romaji_asr")
    assert not any(p.name == "evil.txt" for p in tmp_path.parent.rglob("evil.txt"))


@pytest.mark.parametrize("value", [None, "3dB", True, float("nan"), float("inf")])
def test_bad_numbers_are_invalid_params(value):
    with pytest.raises(InvalidParams):
        _number({"gpu_limit_pct": value}, "gpu_limit_pct", 100, int)


def test_numbers_and_defaults():
    assert _number({}, "gpu_limit_pct", 100, int) == 100
    assert _number({"mmo_backing_gain_db": -3}, "mmo_backing_gain_db", 0.0, float) == -3.0


@pytest.mark.usefixtures("models_dir")
def test_lyric_catalog_pins_checksums():
    from vopre_sidecar import models

    catalog = models.catalog(allow_network=False)["models"]
    for model_id in ("lyric:tifa", "lyric:pinyin_asr", "lyric:romaji_asr", "lyric:kashi_g2p"):
        for f in catalog[model_id]["files"]:
            assert f["size"] and len(f["sha256"]) == 64, (model_id, f["path"])
    for model_id, expected_dir in (
        ("lyric:tifa", "tifa-1.0-onnx"),
        ("lyric:pinyin_asr", "pinyinASR"),
        ("lyric:romaji_asr", "romajiASR"),
        ("game:small", "GAME-1.0.3-small-onnx"),
    ):
        assert expected_dir in catalog[model_id].get("unpacked_dirs", [])


def test_missing_lyric_models_warning_is_localized(tmp_path):
    from vopre_sidecar.i18n import set_language
    from vopre_sidecar.lyric_mapping import LyricOptions
    from vopre_sidecar.pack_export import render_warning
    from vopre_sidecar.vocal_postproc import VocalNote

    notes = [VocalNote(0.0, 0.5, 60)]
    opts = LyricOptions(enabled=True, language="ja")
    out_notes, warnings = lyric_pipeline.align_and_map_lyrics(
        str(tmp_path / "missing.wav"), notes, opts, str(tmp_path), use_gpu=False
    )
    assert len(out_notes) == 1
    assert warnings == [("lyrics.warn.missing_models", {"lang": "ja"})]
    try:
        set_language("en")
        assert "ja" in render_warning(warnings[0])
        assert "not installed" in render_warning(warnings[0])
        set_language("zhtw")
        assert "缺少歌詞模型" in render_warning(warnings[0])
    finally:
        set_language("zhtw")

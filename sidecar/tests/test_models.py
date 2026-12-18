"""The model catalog and the guarantee that nothing downloads a model at run time.

These import torch, onnxruntime and audio-separator (a few seconds) but need no network:
tests/data/download_checks.json is a trimmed copy of UVR's list with the entries we use.
"""

import os
import re
import shutil
from pathlib import Path

import pytest
import requests

from vopre_sidecar import config, models

DATA = Path(__file__).parent / "data"
REAL_MODELS = Path(__file__).resolve().parents[2] / ".data" / "models"


@pytest.fixture(autouse=True)
def _no_network(monkeypatch):
    def refuse(*args, **kwargs):
        raise AssertionError(f"network access: {args} {kwargs}")

    monkeypatch.setattr(requests.Session, "request", refuse)
    monkeypatch.setattr("urllib.request.urlopen", refuse)
    import torch.hub

    monkeypatch.setattr(torch.hub, "load_state_dict_from_url", refuse)


@pytest.fixture
def models_dir():
    """An empty models folder with UVR's list in it; the catalog cache is reset around each test."""
    shutil.rmtree(config.MODEL_DIR, ignore_errors=True)
    os.makedirs(config.MODEL_DIR)
    shutil.copy(DATA / "download_checks.json", config.MODEL_DIR)
    models._cached = None
    yield Path(config.MODEL_DIR)
    models._cached = None


def _install(catalog, model_ids, root):
    for model_id in model_ids:
        for f in catalog["models"][model_id]["files"]:
            path = root.joinpath(*f["path"].split("/"))
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"x")


def test_catalog_shape(models_dir):
    cat = models.catalog()
    assert set(cat) == {"sep_modes", "game_sizes", "shared", "models"}
    assert set(cat["sep_modes"]) == {"fast", "quality"}
    assert set(cat["game_sizes"]) == {"small", "medium", "large"}
    referenced = {i for ids in [*cat["sep_modes"].values(), *cat["game_sizes"].values(), cat["shared"]] for i in ids}
    assert referenced == set(cat["models"])
    assert {"Kim_Vocal_2.onnx", "game:small", "beat_this", config.DEREVERB_MODEL_NAME} <= referenced
    for model_id, spec in cat["models"].items():
        assert isinstance(spec["size_mb"], int) and spec["size_mb"] > 0, model_id
        assert spec["files"], model_id
        for f in spec["files"]:
            assert set(f) == {"url", "path", "size", "sha256"}
            assert f["url"].startswith("https://"), f
            assert f["path"] and "\\" not in f["path"] and not f["path"].startswith("/") and ".." not in f["path"]
            assert f["size"] is None or (isinstance(f["size"], int) and f["size"] > 0)
            assert f["sha256"] is None or re.fullmatch(r"[0-9a-f]{64}", f["sha256"])


def test_catalog_follows_audio_separator(models_dir):
    cat = models.catalog()
    files = {model_id: [f["path"] for f in spec["files"]] for model_id, spec in cat["models"].items()}
    # MDX / VR: one file each; RoFormer: the checkpoint and its yaml config
    assert files["Kim_Vocal_2.onnx"] == ["Kim_Vocal_2.onnx"]
    assert files["model_bs_roformer_ep_317_sdr_12.9755.ckpt"] == [
        "model_bs_roformer_ep_317_sdr_12.9755.ckpt",
        "model_bs_roformer_ep_317_sdr_12.9755.yaml",
    ]
    karaoke = files["mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt"]
    assert len(karaoke) == 2 and karaoke[1].endswith(".yaml")
    # The lists audio-separator reads at load time
    assert set(files[models.SEPARATOR_LISTS]) == {"download_checks.json", "vr_model_data.json", "mdx_model_data.json"}
    # Published checksums come with the separation models
    for model_id in models.separator_models():
        assert all(f["sha256"] for f in cat["models"][model_id]["files"]), model_id
    # The layout the engine loads from
    assert files["beat_this"] == [os.path.relpath(config.BEAT_THIS_CHECKPOINT, config.MODEL_DIR)]
    assert files["game:small"] == ["GAME-1.0.3-small-onnx.zip"]
    # Building it wrote nothing to the models folder
    assert sorted(os.listdir(models_dir)) == ["download_checks.json"]


def test_missing_and_installed(models_dir):
    cat = models.catalog()
    need = models.required("fast", "small")
    assert need == cat["sep_modes"]["fast"] + cat["game_sizes"]["small"] + cat["shared"]
    assert models.missing(need) == [i for i in need]  # download_checks.json alone doesn't complete the lists
    _install(cat, need, models_dir)
    assert models.missing(need) == []
    assert models.missing(models.required("quality", "large")) == [*cat["sep_modes"]["quality"], "game:large"]
    assert models.required(None, "small") == ["game:small", *cat["shared"]]


def test_missing_without_uvr_list_never_fetches(models_dir):
    os.remove(models_dir / "download_checks.json")
    (models_dir / "Kim_Vocal_2.onnx").write_bytes(b"x")
    with pytest.raises(models.ListsNotInstalled):
        models.catalog(allow_network=False)
    missing = models.missing(models.required("fast", "small"))
    assert models.SEPARATOR_LISTS in missing and "Kim_Vocal_2.onnx" not in missing


def test_separator_never_downloads(models_dir, monkeypatch):
    from vopre_sidecar import audio_sep

    sep = audio_sep._separator(output_dir=str(models_dir))
    with pytest.raises(audio_sep.ModelFileMissing):
        sep.load_model(model_filename="Kim_Vocal_2.onnx")
    assert sorted(os.listdir(models_dir)) == ["download_checks.json"]


def test_beat_this_never_downloads(monkeypatch, tmp_path):
    from vopre_sidecar import beat_grid

    monkeypatch.setattr(beat_grid, "BEAT_THIS_CHECKPOINT", str(tmp_path / "beat_this-final0.ckpt"))
    beat_grid._get_beat_model.cache_clear()
    with pytest.raises(FileNotFoundError):
        beat_grid._get_beat_model("cpu")


def test_game_never_downloads(tmp_path):
    from vopre_sidecar import game_engine

    assert not game_engine.is_game_model_installed(str(tmp_path), "small")
    with pytest.raises(FileNotFoundError):
        game_engine.GameExtractor(str(tmp_path), use_gpu=False, model_size="small")


@pytest.mark.skipif(
    not (REAL_MODELS / "Kim_Vocal_2.onnx").is_file(), reason="needs the installed fast models in .data/models"
)
@pytest.mark.parametrize("model", ["Kim_Vocal_2.onnx", "UVR_MDXNET_KARA_2.onnx", config.DEREVERB_MODEL_NAME])
def test_installed_models_load_offline(monkeypatch, tmp_path, model):
    """With the catalog's files present, audio-separator loads the model without touching the network."""
    from vopre_sidecar import audio_sep

    monkeypatch.setattr(audio_sep, "MODEL_DIR", str(REAL_MODELS))
    sep = audio_sep._separator(output_dir=str(tmp_path))
    sep.load_model(model_filename=model)
    assert sep.model_instance is not None

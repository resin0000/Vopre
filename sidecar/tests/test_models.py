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
from vopre_sidecar.local_models import LEAP_XE_VOCAL_MODEL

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


def _install(catalog, model_ids, root):
    for model_id in model_ids:
        for f in catalog["models"][model_id]["files"]:
            path = root.joinpath(*f["path"].split("/"))
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"x")


def test_catalog_shape(models_dir):
    cat = models.catalog()
    assert set(cat) == {"sep_modes", "dereverb_tiers", "game_sizes", "lyric_models", "duet_models", "shared", "models", "separators"}
    assert set(cat["sep_modes"]) == {"fast", "balanced", "quality"}
    assert set(cat["dereverb_tiers"]) == {"fast", "balanced", "quality"}
    assert all(set(tier) == {"balanced", "heavy"} for tier in cat["dereverb_tiers"].values())
    dereverb = {m for tier in cat["dereverb_tiers"].values() for m in tier.values()}
    assert set(cat["game_sizes"]) == {"small", "medium", "large"}
    assert set(cat["duet_models"]) == set(config.DUET_MODELS)
    referenced = {i for ids in [*cat["sep_modes"].values(), *cat["game_sizes"].values(), cat["shared"]] for i in ids}
    referenced |= dereverb
    referenced |= {m for ids in cat["lyric_models"].values() for m in ids}
    referenced |= {m for ids in cat["duet_models"].values() for m in ids}
    assert referenced | set(cat["separators"]) == set(cat["models"])
    for model_id in config.DUET_MODELS.values():
        assert cat["models"][model_id]["role"] == "duet", model_id
    assert {config.SEP_MODES["fast"]["stage1"], "game:small", "beat_this"} <= referenced
    # De-reverb is optional: its models are presets, never "shared"
    assert not dereverb & set(cat["shared"])
    for model_id in dereverb:
        assert cat["separators"][model_id]["steps"] == ["dereverb"], model_id
    for model_id, spec in cat["models"].items():
        assert isinstance(spec["name"], str) and spec["name"], model_id
        assert isinstance(spec["arch"], str) and spec["arch"], model_id
        if model_id in cat["separators"]:
            assert spec["name"] == cat["separators"][model_id]["name"], model_id
            assert spec["arch"] == cat["separators"][model_id]["arch"], model_id
        else:
            assert isinstance(spec.get("role"), str) and spec["role"], model_id
        assert isinstance(spec["size_mb"], int) and spec["size_mb"] >= 0, model_id
        assert spec["size_mb"] > 0 or model_id not in referenced, model_id
        assert spec["files"], model_id
        for f in spec["files"]:
            assert set(f) == {"url", "mirrors", "path", "size", "sha256"}
            assert f["url"].startswith("https://"), f
            assert all(m.startswith("https://") and m != f["url"] for m in f["mirrors"]), f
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
    karaoke = files["bs_roformer_karaoke_anvuew.ckpt"]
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


PRESET_STEPS = {
    "Kim_Vocal_2.onnx": ["vocals"],
    "UVR-MDX-NET-Voc_FT.onnx": ["vocals"],
    "model_bs_roformer_ep_317_sdr_12.9755.ckpt": ["vocals"],
    "UVR_MDXNET_KARA_2.onnx": ["karaoke"],
    "bs_roformer_karaoke_anvuew.ckpt": ["karaoke"],
    "bs_leap_xe_voc.ckpt": ["vocals"],
    "mel_band_roformer_karaoke_gabox.ckpt": ["karaoke"],
    **{model_id: ["dereverb"] for model_id in models.dereverb_models()},
}


def test_separators_in_catalog(models_dir):
    seps = models.catalog()["separators"]
    for model_id, steps in PRESET_STEPS.items():
        assert seps[model_id]["steps"] == steps, model_id
    kim = seps["Kim_Vocal_2.onnx"]
    assert kim["name"] == "Kim Vocal 2" and kim["arch"] == "MDX"
    assert kim["stems"] == ["vocals", "instrumental"] and kim["sdr"]["vocals"] > 5
    assert seps["model_bs_roformer_ep_317_sdr_12.9755.ckpt"]["arch"] == "MDXC"
    for info in seps.values():
        assert set(info) == {"name", "arch", "stems", "sdr", "steps"}
        assert info["arch"] in {"VR", "MDX", "MDXC", "Demucs", "Stem Fission"}
        assert info["name"] and ":" not in info["name"]
        assert all(s == s.lower() for s in info["stems"])
        assert all(isinstance(v, float) for v in info["sdr"].values())
        assert set(info["steps"]) <= {"vocals", "karaoke", "dereverb"}
    # Demucs: four checkpoints and the yaml that names them, all straight into the models folder
    demucs = [f["path"] for f in models.catalog()["models"]["htdemucs_ft.yaml"]["files"]]
    assert len(demucs) == 5 and demucs[-1] == "htdemucs_ft.yaml" and all("/" not in p for p in demucs)
    assert seps["htdemucs_ft.yaml"]["steps"] == []
    assert sorted(os.listdir(models_dir)) == ["download_checks.json"]


@pytest.mark.parametrize(
    ("name", "filename", "stems", "steps"),
    [
        ("Kim Vocal 2", "Kim_Vocal_2.onnx", ["vocals", "instrumental"], ["vocals"]),
        ("UVR-MDX-NET Inst HQ 3", "UVR-MDX-NET-Inst_HQ_3.onnx", ["instrumental", "vocals"], ["vocals"]),
        (
            "MelBand Roformer | Vocals by Kimberley Jensen",
            "vocals_mel_band_roformer.ckpt",
            ["vocals", "other"],
            ["vocals"],
        ),
        ("UVR-MDX-NET Karaoke 2", "UVR_MDXNET_KARA_2.onnx", ["instrumental", "vocals"], ["karaoke"]),
        ("5_HP-Karaoke-UVR", "5_HP-Karaoke-UVR.pth", ["instrumental", "vocals"], ["karaoke"]),
        ("UVR-BVE-4B_SN-44100-2", "UVR-BVE-4B_SN-44100-2.pth", [], ["karaoke"]),
        ("MelBand Roformer | Karaoke by becruily", "mel_band_roformer_karaoke_becruily.ckpt", [], ["karaoke"]),
        # no stems listed: decided by name
        ("MelBand Roformer | Vocals FV4 by Gabox", "mel_band_roformer_vocals_fv4_gabox.ckpt", [], ["vocals"]),
        ("MelBand Roformer | INSTV7 by Gabox", "mel_band_roformer_instrumental_instv7_gabox.ckpt", [], ["vocals"]),
        ("MelBand Roformer Kim | FT 3 by unwa", "mel_band_roformer_kim_ft3_unwa.ckpt", [], ["vocals"]),
        (
            "MelBand Roformer | Instrumental Bleedless V2 by Gabox",
            "mel_band_roformer_instrumental_bleedless_v2_gabox.ckpt",
            [],
            ["vocals"],
        ),
        (
            "MelBand Roformer | Instrumental Fullness Noisy V4 by Gabox",
            "mel_band_roformer_instrumental_fullness_noise_v4_gabox.ckpt",
            [],
            ["vocals"],
        ),
        ("BS Roformer SW by jarredou", "BS-Roformer-SW.ckpt", [], []),
        # de-reverb / de-echo (step 3): a dry stem, or no stems listed and the name says so
        ("UVR-DeEcho-DeReverb by FoxJoy", "UVR-DeEcho-DeReverb.pth", ["no reverb", "reverb"], ["dereverb"]),
        ("UVR-De-Echo-Normal by FoxJoy", "UVR-De-Echo-Normal.pth", ["no echo", "echo"], ["dereverb"]),
        ("Reverb HQ By FoxJoy", "Reverb_HQ_By_FoxJoy.onnx", ["reverb", "no reverb"], ["dereverb"]),
        (
            "MDX23C De-Reverb by aufr33-jarredou",
            "MDX23C-De-Reverb-aufr33-jarredou.ckpt",
            ["dry", "no dry"],
            ["dereverb"],
        ),
        ("BS-Roformer-De-Reverb", "deverb_bs_roformer_8_384dim_10depth.ckpt", ["noreverb", "reverb"], ["dereverb"]),
        ("MelBand Roformer | De-Reverb Big by Sucial", "dereverb_big_mbr_ep_362.ckpt", [], ["dereverb"]),
        ("Some De-Reverb", "x.ckpt", ["reverb", "other"], []),  # no dry stem to keep
        # not voice vs music
        ("UVR-DeNoise by FoxJoy", "UVR-DeNoise.pth", ["noise", "no noise"], []),
        ("MelBand Roformer | Denoise-Debleed by Gabox", "mel_band_roformer_denoise_debleed_gabox.ckpt", [], []),
        ("BS Roformer | Male-Female by aufr33", "bs_roformer_male_female_by_aufr33_sdr_7.2889.ckpt", [], []),
        (
            "MelBand Roformer | Aspiration by Sucial",
            "aspiration_mel_band_roformer_sdr_18.9845.ckpt",
            ["aspiration", "other"],
            [],
        ),
        ("MelBand Roformer | Bleed Suppressor V1 by unwa-97chris", "x.ckpt", ["instrumental", "bleed"], []),
        ("UVR-MDX-NET Crowd HQ 1 By Aufr33", "UVR-MDX-NET_Crowd_HQ_1.onnx", ["no crowd", "crowd"], []),
        ("kuielab_a_drums", "kuielab_a_drums.onnx", ["drums", "no drums"], []),
        ("htdemucs_6s", "htdemucs_6s.yaml", ["vocals", "drums", "bass", "guitar", "piano", "other"], []),
        ("htdemucs", "htdemucs.yaml", ["vocals", "drums", "bass", "other"], []),
    ],
)
def test_classify_steps(name, filename, stems, steps):
    assert models.classify_steps(name, filename, stems) == steps


def test_vip_models_are_left_out(models_dir):
    """UVR's VIP models come from a repo where some files are gone (404): neither listed nor downloadable."""
    cat = models.catalog()
    for vip in ("UVR-MDX-NET_Main_340.onnx", "MDX23C_D1581.ckpt"):
        assert vip not in cat["separators"] and vip not in cat["models"]
    urls = [f["url"] for spec in cat["models"].values() for f in spec["files"]]
    assert not any("Anjok0109" in url for url in urls)  # the VIP repo


def test_display_name():
    assert models.display_name("MDX-Net Model VIP: UVR-MDX-NET_Main_340") == "UVR-MDX-NET_Main_340"
    assert models.display_name("VR Arch Single Model v5: 1_HP-UVR") == "1_HP-UVR"
    assert models.display_name("Demucs v4: htdemucs_ft") == "htdemucs_ft"
    assert (
        models.display_name("Roformer Model: MelBand Roformer Kim | Inst V1 by Unwa")
        == "MelBand Roformer Kim | Inst V1 by Unwa"
    )


@pytest.mark.skipif(
    not (REAL_MODELS / "download_checks.json").is_file(), reason="needs UVR's full list in .data/models"
)
def test_full_uvr_list(models_dir):
    """Every model in UVR's full list gets files and a classification, offline."""
    shutil.copy(REAL_MODELS / "download_checks.json", models_dir)
    cat = models.catalog(allow_network=False)
    seps = cat["separators"]
    assert len(seps) > 150
    for model_id, steps in PRESET_STEPS.items():
        assert seps[model_id]["steps"] == steps, model_id
    for model_id in seps:
        files = cat["models"][model_id]["files"]
        assert files and all(f["url"].startswith("https://") for f in files), model_id
        assert all(f["path"] and "/" not in f["path"] and "\\" not in f["path"] for f in files), model_id
    by_step = {step: sum(step in i["steps"] for i in seps.values()) for step in ("vocals", "karaoke", "dereverb")}
    assert by_step["vocals"] > 80 and 6 <= by_step["karaoke"] <= 20 and 8 <= by_step["dereverb"] <= 20, by_step
    assert not any(i["steps"] for i in seps.values() if i["arch"] == "Demucs")
    vip = {"MDX23C-8KFFT-InstVoc_HQ_2.ckpt", "MDX23C_D1581.ckpt", "UVR-MDX-NET-Inst_full_292.onnx"}
    assert not vip & set(cat["models"])
    assert not any(
        "Anjok0109" in url
        for spec in cat["models"].values()
        for f in spec["files"]
        for url in [f["url"], *f["mirrors"]]
    )
    # audio-separator offers a second source for its models; the app falls back to it.
    assert cat["models"]["Kim_Vocal_2.onnx"]["files"][0]["mirrors"]


def test_custom_sep_validation(models_dir):
    ok = {"vocals": "Kim_Vocal_2.onnx", "karaoke": "mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt"}
    assert models.custom_sep_error(ok) is None
    bad = [
        (None, "custom_sep must be"),
        ({"vocals": "Kim_Vocal_2.onnx"}, "custom_sep must be"),
        ({**ok, "extra": "x"}, "unknown custom_sep keys"),
        ({**ok, "vocals": "nope.onnx"}, "'nope.onnx' is not a separator model"),
        ({**ok, "vocals": "UVR_MDXNET_KARA_2.onnx"}, "does not fit the vocals step"),
        ({**ok, "karaoke": "Kim_Vocal_2.onnx"}, "does not fit the karaoke step"),
        ({**ok, "karaoke": config.DEREVERB_MODEL_NAME}, "it fits: dereverb"),
        ({**ok, "karaoke": "htdemucs_ft.yaml"}, "it fits: no step"),
    ]
    for custom, message in bad:
        assert message in (models.custom_sep_error(custom) or ""), custom
    assert models.required("custom", "small", ok) == [ok["vocals"], ok["karaoke"], "game:small", *models._shared()]


def test_dereverb_validation(models_dir):
    for model_id in models.dereverb_models():
        assert models.dereverb_error(model_id) is None, model_id
    bad = [
        (None, "dereverb must be"),
        ("", "dereverb must be"),
        ("nope.pth", "'nope.pth' is not a separator model"),
        ("Kim_Vocal_2.onnx", "is not a de-reverb model (it fits: vocals)"),
    ]
    for model_id, message in bad:
        assert message in (models.dereverb_error(model_id) or ""), model_id
    # Step 3 comes after separation; off (None) needs no de-reverb model
    fast = config.SEP_MODES["fast"]
    assert models.required("fast", "small", dereverb="d.pth") == [
        fast["stage1"],
        fast["stage2"],
        "d.pth",
        "game:small",
        *models._shared(),
    ]
    assert models.required(None, "small", dereverb="d.pth") == ["d.pth", "game:small", *models._shared()]
    assert config.DEREVERB_MODEL_NAME not in models.required("fast", "small")


def test_custom_sep_quality_name():
    fast = config.SEP_MODES["fast"]
    pair = {"vocals": fast["stage1"], "karaoke": fast["stage2"]}
    assert config.resolve_sep_mode("custom", pair) is fast  # a preset pair keeps its cached stems
    a = config.resolve_sep_mode("custom", {"vocals": "a.onnx", "karaoke": fast["stage2"]})
    b = config.resolve_sep_mode("custom", {"vocals": "b.onnx", "karaoke": fast["stage2"]})
    assert (a["stage1"], a["stage2"]) == ("a.onnx", fast["stage2"])
    assert a["quality_name"] != b["quality_name"] and "a.onnx" in a["quality_name"]
    assert fast["stage2"] in a["quality_name"]
    assert config.resolve_sep_mode("quality") is config.SEP_MODES["quality"]


def test_missing_and_installed(models_dir):
    cat = models.catalog()
    need = models.required("fast", "small")
    assert need == cat["sep_modes"]["fast"] + cat["game_sizes"]["small"] + cat["shared"]
    assert models.missing(need) == [i for i in need]  # download_checks.json alone doesn't complete the lists
    _install(cat, need, models_dir)
    assert models.missing(need) == []
    assert models.missing(models.required("quality", "large")) == [*cat["sep_modes"]["quality"], "game:large"]
    assert models.required(None, "small") == ["game:small", *cat["shared"]]


def test_dettato_is_a_pinned_shared_model(models_dir):
    cat = models.catalog()
    assert "dettato" in cat["shared"] and "dettato" in models.required(None, "small")
    files = cat["models"]["dettato"]["files"]
    assert sorted(f["path"] for f in files) == [
        "dettato/dettato-evidence/config.json",
        "dettato/dettato-evidence/model.safetensors",
        "dettato/dettato/config.json",
        "dettato/dettato/model.safetensors",
    ]
    # Fixed to a Hugging Face commit, and every file has its size and hash for the app to verify
    assert all(re.search(r"/resolve/[0-9a-f]{40}/", f["url"]) and f["size"] and f["sha256"] for f in files)
    assert cat["models"]["dettato"]["size_mb"] * 1024 * 1024 >= sum(f["size"] for f in files)


def test_dettato_install_check(models_dir):
    cat = models.catalog()
    assert models.missing(["dettato"]) == ["dettato"]
    files = cat["models"]["dettato"]["files"]
    for f in files[:-1]:  # one file short: still missing
        path = models_dir / f["path"]
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"x")
    assert models.missing(["dettato"]) == ["dettato"]
    path = models_dir / files[-1]["path"]
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(b"x")
    assert models.missing(["dettato"]) == []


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


def test_local_separator_loads_only_installed_files(models_dir, tmp_path):
    """A model audio-separator doesn't list: its files come from our own registry, and are never fetched."""
    from vopre_sidecar import audio_sep

    model = LEAP_XE_VOCAL_MODEL
    sep = audio_sep._separator(output_dir=str(tmp_path))
    with pytest.raises(audio_sep.ModelFileMissing):
        sep.load_model(model_filename=model)
    _install(models.catalog(), [model], models_dir)
    filename, arch, _, path, yaml_name = sep.download_model_files(model)
    assert (filename, arch, yaml_name) == (model, "MDXC", "leap_xe_config_voc.yaml")
    assert path == str(models_dir / model)


def test_dereverb_keeps_the_dry_output(tmp_path):
    from vopre_sidecar import audio_sep
    from vopre_sidecar.user_errors import UserError

    def outputs(*stems):
        return [f"02_Main_Vocal_({s})_model.wav" for s in stems]

    for stems, dry in [
        (("No Reverb", "Reverb"), "No Reverb"),
        (("reverb", "noreverb"), "noreverb"),
        (("Dry", "No Dry"), "Dry"),
        (("No Echo", "Echo"), "No Echo"),
    ]:
        picked = audio_sep._pick_dry_output(outputs(*stems), str(tmp_path), "model")
        assert picked == str(tmp_path / f"02_Main_Vocal_({dry})_model.wav"), stems
    with pytest.raises(UserError):
        audio_sep._pick_dry_output(outputs("Reverb", "Other"), str(tmp_path), "model")


def test_beat_this_never_downloads(monkeypatch, tmp_path):
    from vopre_sidecar import beat_grid

    monkeypatch.setattr(beat_grid, "BEAT_THIS_CHECKPOINT", str(tmp_path / "beat_this-final0.ckpt"))
    with pytest.raises(FileNotFoundError):
        beat_grid._load_beat_model("cpu")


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

"""model_choices.yml：換模型時打錯字、放錯步驟、忘了寫大小，都要在這裡被擋下。"""

import pytest
import yaml

from vopre_sidecar import config, duet, model_choices, models

MODEL = "model_bs_roformer_ep_317_sdr_12.9755.ckpt"


def _text(**changes):
    data = {
        "separation": {tier: {"vocals": "v", "karaoke": "k"} for tier in model_choices.TIERS},
        "dereverb": {tier: {"balanced": "b", "heavy": "h"} for tier in model_choices.TIERS},
        "duet": {"male_female": "mf", "singers": "s"},
    }
    return yaml.safe_dump({**data, **changes})


def test_every_chosen_model_exists_fits_its_step_and_has_a_size(models_dir):
    catalog = models.catalog(allow_network=False)
    chosen = [(m, step) for tier in model_choices.SEPARATION.values() for step, m in tier.items()]
    chosen += [(m, "dereverb") for tier in model_choices.DEREVERB.values() for m in tier.values()]
    for model, step in chosen:
        assert step in catalog["separators"][model]["steps"], f"{model} does not fit {step}"
        assert catalog["models"][model]["size_mb"] > 0, f"add {model} to sizes_mb in model_choices.yml"


def test_duet_models_give_the_two_singers_and_have_a_size(models_dir):
    catalog = models.catalog(allow_network=False)
    for mode, model in model_choices.DUET.items():
        stems = catalog["separators"][model]["stems"]  # 清單沒寫聲部的模型是空的，只能實際跑才知道
        assert not stems or tuple(stems) == duet._SINGER_TAGS[mode], f"{model} gives {stems}"
        assert catalog["models"][model]["size_mb"] > 0, f"add {model} to sizes_mb in model_choices.yml"


def test_hidden_models_stay_only_for_those_who_have_them(models_dir, monkeypatch):
    monkeypatch.setattr(models, "HIDDEN", frozenset({MODEL}))
    catalog = models.catalog(allow_network=False)
    assert MODEL not in catalog["separators"] and MODEL not in catalog["models"]

    (models_dir / MODEL).write_bytes(b"x")
    models._cached = None
    catalog = models.catalog(allow_network=False)
    assert MODEL in catalog["separators"] and MODEL in catalog["models"]


def test_mistakes_are_reported():
    for text, message in (
        (_text(separation={"fast": {"vocals": "v", "karaoke": "k"}}), "separation needs exactly"),
        (_text(dereverb={tier: {"heavy": "h"} for tier in model_choices.TIERS}), "dereverb.fast needs exactly"),
        (_text(duet={"singers": "s"}), "duet needs exactly"),
        (_text(hidden=["v"]), "still used: v"),
        (_text(hidden=["mf"]), "still used: mf"),
    ):
        with pytest.raises(ValueError, match=message):
            model_choices.parse(text)


def test_cached_stems_are_tied_to_their_models():
    """現有組合沿用舊名字（已分離的歌不用重跑）；換了模型就不會沿用舊分軌。"""
    assert config._sep_info("Kim_Vocal_2.onnx", "UVR_MDXNET_KARA_2.onnx")["quality_name"].startswith("MDX (")
    assert config._sep_info("new.ckpt", "UVR_MDXNET_KARA_2.onnx")["quality_name"] == "Custom (new.ckpt + UVR_MDXNET_KARA_2.onnx)"


def test_the_catalog_lists_the_three_tiers(models_dir):
    assert list(config.SEP_MODES) == ["fast", "balanced", "quality"]
    catalog = models.catalog(allow_network=False)
    balanced = config.SEP_MODES["balanced"]
    assert catalog["sep_modes"]["balanced"] == [balanced["stage1"], balanced["stage2"]]
    assert balanced["stage1"] in catalog["models"]

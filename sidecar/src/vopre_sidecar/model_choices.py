"""讀 model_choices.yml：各品質用哪些分離模型、藏哪些模型。要換模型請改那份檔案，不是這裡。"""

from importlib import resources

import yaml

TIERS = ("fast", "balanced", "quality")
DUET_MODES = ("male_female", "singers")


def _models(models, where, keys):
    """{欄位: 模型}；少寫、多寫或空白時說清楚是哪裡。"""
    if set(models or {}) != set(keys) or not all(isinstance(m, str) and m for m in models.values()):
        raise ValueError(f"model_choices.yml: {where} needs exactly {', '.join(keys)}")
    return dict(models)


def _tiers(data, section, keys):
    """{品質: {欄位: 模型}}"""
    tiers = data.get(section) or {}
    if set(tiers) != set(TIERS):
        raise ValueError(f"model_choices.yml: {section} needs exactly {', '.join(TIERS)}")
    return {tier: _models(tiers[tier], f"{section}.{tier}", keys) for tier in TIERS}


def parse(text):
    data = yaml.safe_load(text)
    separation = _tiers(data, "separation", ("vocals", "karaoke"))
    dereverb = _tiers(data, "dereverb", ("balanced", "heavy"))
    duet = _models(data.get("duet"), "duet", DUET_MODES)
    hidden = frozenset(data.get("hidden") or ())
    used = {m for models in (*separation.values(), *dereverb.values(), duet) for m in models.values()}
    if hidden & used:
        raise ValueError(f"model_choices.yml: hidden models are still used: {', '.join(sorted(hidden & used))}")
    return separation, dereverb, duet, hidden, dict(data.get("sizes_mb") or {})


SEPARATION, DEREVERB, DUET, HIDDEN, SIZES_MB = parse(
    resources.files(__package__).joinpath("model_choices.yml").read_text(encoding="utf-8")
)

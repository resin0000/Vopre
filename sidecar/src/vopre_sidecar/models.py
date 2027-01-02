"""
The model files the engine uses: where each one comes from, where it goes and whether it is there.

The sidecar never downloads models. `catalog()` lists every file, the app downloads them into the
models folder, and `job.run` refuses to start (MODELS_MISSING) until the files it needs are present.

Separation models come from audio-separator, so their files are whatever the installed
audio-separator would fetch itself. `_separator_files` runs audio-separator's own lookup
(`Separator.download_model_files` and `load_model_data_using_hash`) on a stand-in object whose
download methods record the URL and target instead of fetching. That covers the model file, the
MDXC/RoFormer yaml config and the small JSON lists audio-separator reads at load time
(`download_checks.json`, `vr_model_data.json`, `mdx_model_data.json`). SHA-256 values come from the
`model-checksums.json` bundled with audio-separator, which it checks again when it loads a model.

Only one piece of that lookup reads a file that isn't bundled with audio-separator: UVR's
`download_checks.json`, the list that says which models exist and what files they need. When it
isn't in the models folder yet, building the catalog fetches it (about 30 KB, in memory only).

`separators` describes every model audio-separator can load (`Separator.list_supported_model_files`),
for the model browser and the Custom separation mode. `classify_steps` decides which step each one
fits (the two separation steps, or the optional de-reverb); it is a name heuristic, see its docstring.
"""

from __future__ import annotations

import logging
import math
import os
import posixpath
import re
import shutil
import tempfile
import threading

from . import backing_dettato
from .config import (
    BACKING_ENGINE,
    BEAT_THIS_CHECKPOINT,
    DEREVERB_TIERS,
    DUET_MODELS,
    MODEL_DIR,
    SEP_MODES,
)
from .game_engine import GAME_MODEL_VARIANTS, game_zip_name, is_game_model_installed
from .local_models import LOCAL_SEPARATORS
from .model_choices import HIDDEN, SIZES_MB

STEP_VOCALS = "vocals"  # step 1: song → vocals + instrumental
STEP_KARAOKE = "karaoke"  # step 2: vocals → lead + backing
STEP_DEREVERB = "dereverb"  # step 3 (optional): lead → dry copy for MIDI

# Approximate download sizes (MB), only for "about 1.2 GB" hints before a download. Those of the
# separation models are in model_choices.yml.
_SIZE_MB = {
    "beat_this": 77,
    backing_dettato.DETTATO_MODEL_ID: 82,
    "game:small": 44,
    "game:medium": 171,
    "game:large": 345,
    "lyric:tifa": 200,
    "lyric:pinyin_asr": 168,
    "lyric:romaji_asr": 168,
    "lyric:kashi_g2p": 135,
}

_LYRIC_TIFA_ZIP = "TIFA-1.0.zip"
_LYRIC_TIFA_URL = "https://github.com/openvpi/TIFA/releases/download/v1.0.0/TIFA-1.0.zip"
_XIANTAIDU = "https://github.com/Xiantaidu"
# (位元組數, sha256)：GitHub release 上公布的值，下載後逐一核對，換檔就會被擋下
_LYRIC_CHECKS = {
    "tifa": (150808541, "36595b2746f0d1183346fd448c7b99df9d7c51fd403bc45025438c3ebf439396"),
    "pinyin": (176065118, "8d9dafe94c4a50593a93130698e28a6330740d1b67f09740841acf1964b73739"),
    "romaji": (175792074, "8aa7e5c6f66cbe00018a33717531bd7f14e096fb6a7f0fcaf4e7c21623e62166"),
    "kashi_model": (130943595, "ba29430093a884ab1cc734839730c496d61e97e41f11e03884005aafcb4a9525"),
    "kashi_lexicon": (10875916, "dc2f0c9985cefc1e1bf06ce8720afb08d14f2b1c478c57f91b026adfe0eb591b"),
}
_LYRIC_MODELS = {
    "zh": ["lyric:tifa", "lyric:pinyin_asr"],
    "ja": ["lyric:tifa", "lyric:romaji_asr", "lyric:kashi_g2p"],
}

# The small JSON lists audio-separator reads when it loads a model (see the module docstring)
SEPARATOR_LISTS = "audio-separator:lists"

# final0: trained on all data except GTZAN, seed 0; what beat_this uses by default.
# Size and SHA-256 of the file served at CHECKPOINT_URL/final0.ckpt (beat_this 1.1.0).
_BEAT_THIS_SIZE = 81058141
_BEAT_THIS_SHA256 = "8c328b45f59d8dd3dff219253ff6a8d6482be57d0133a29140e2febbf8eb8331"

_lock = threading.Lock()
_cached: dict | None = None


class ListsNotInstalled(Exception):
    """download_checks.json isn't in the models folder and fetching it wasn't allowed."""


def separator_models() -> list[str]:
    """Every preset's audio-separator model: both stages of each quality, and each de-reverb preset."""
    ids = [m for info in SEP_MODES.values() for m in (info["stage1"], info["stage2"])]
    return list(dict.fromkeys([*ids, *dereverb_models()]))


def dereverb_models() -> list[str]:
    """Every model of DEREVERB_TIERS, once."""
    return list(dict.fromkeys(m for tier in DEREVERB_TIERS.values() for m in tier.values()))


def catalog(allow_network: bool = True) -> dict:
    """The `models.catalog` result (see ModelCatalog in crates/vopre-protocol). Built once per process."""
    global _cached
    with _lock:
        if _cached is None:
            _cached = _build_catalog(allow_network)
        return _cached


def required(
    sep_mode: str | None,
    game_size: str,
    custom_sep: dict | None = None,
    dereverb: str | None = None,
    mode: str = "separate",
    run_main_midi: bool = True,
    run_backing_midi: bool = True,
    duet: str | None = None,
) -> list[str]:
    """
    Model ids a job needs, in download order. sep_mode=None: no separation (MIDI/MMO from cached
    stems). sep_mode="custom" takes the two models from custom_sep ({"vocals": id, "karaoke": id}).
    dereverb is the de-reverb model id, None when de-reverb is off or Main MIDI is skipped.
    duet is a DUET_MODELS key, None when duet separation is off.
    """
    ids = []
    if sep_mode == "custom":
        ids += [custom_sep[STEP_VOCALS], custom_sep[STEP_KARAOKE]]
    elif sep_mode is not None:
        info = SEP_MODES[sep_mode]
        ids += [info["stage1"], info["stage2"]]
    is_mmo = mode == "mmo"
    if duet is not None and not is_mmo:
        ids.append(DUET_MODELS[duet])
    if not is_mmo and run_main_midi and dereverb is not None:
        ids.append(dereverb)
    if not is_mmo and run_main_midi:
        ids.append(f"game:{game_size}")
    any_midi = not is_mmo and (run_main_midi or run_backing_midi)
    for model_id in _shared():
        if model_id == SEPARATOR_LISTS:
            ids.append(model_id)
        elif model_id == backing_dettato.DETTATO_MODEL_ID:
            if not is_mmo and run_backing_midi:
                ids.append(model_id)
        elif any_midi or (model_id == "beat_this" and not is_mmo):  # 分軌都要寫速度
            ids.append(model_id)
    return list(dict.fromkeys(ids))


def lyric_required(language: str | None) -> list[str]:
    lang = str(language or "ja").strip().lower()
    return list(_LYRIC_MODELS.get(lang, _LYRIC_MODELS["ja"]))


def missing(ids: list[str]) -> list[str]:
    """The ids whose files aren't all in the models folder. Never touches the network."""
    try:
        files = {model_id: spec["files"] for model_id, spec in catalog(allow_network=False)["models"].items()}
    except ListsNotInstalled:
        # Without UVR's list the exact files are unknown, but audio-separator can't load anything either
        files = None
    from .lyric_pipeline import is_lyric_item_installed

    result = []
    for model_id in ids:
        if model_id.startswith("game:"):
            present = is_game_model_installed(MODEL_DIR, model_id[5:])
        elif model_id.startswith("lyric:"):
            present = is_lyric_item_installed(MODEL_DIR, model_id)
        elif model_id == backing_dettato.DETTATO_MODEL_ID:
            present = backing_dettato.is_installed(MODEL_DIR)
        elif files is not None:
            present = all(os.path.isfile(_local(f["path"])) for f in files.get(model_id, [{"path": model_id}]))
        elif model_id == SEPARATOR_LISTS:
            present = False
        elif model_id == "beat_this":
            present = os.path.isfile(BEAT_THIS_CHECKPOINT)
        else:
            present = os.path.isfile(_local(model_id))
        if not present:
            result.append(model_id)
    return result


# ---------------------------------------------------------------------------
def _shared() -> list[str]:
    ids = [SEPARATOR_LISTS, "beat_this"]
    if BACKING_ENGINE == "dettato":
        ids.append(backing_dettato.DETTATO_MODEL_ID)  # 和聲轉譜引擎（預設）；舊的 Basic Pitch 隨 pip 套件附帶，不用下載
    return ids


def _local(rel_path: str) -> str:
    return os.path.join(MODEL_DIR, *rel_path.split("/"))


def custom_sep_shape_error(custom_sep) -> str | None:
    """What's wrong with the shape of job.run's custom_sep, or None. Doesn't look at the catalog."""
    if not isinstance(custom_sep, dict) or not all(
        isinstance(custom_sep.get(s), str) and custom_sep[s] for s in _STEPS
    ):
        return 'custom_sep must be {"vocals": model id, "karaoke": model id} when sep_mode is "custom"'
    unknown = set(custom_sep) - set(_STEPS)
    if unknown:
        return f"unknown custom_sep keys: {sorted(unknown)}; allowed: {list(_STEPS)}"
    return None


def custom_sep_error(custom_sep) -> str | None:
    """
    Why custom_sep can't be used for a Custom job, or None when it can: both ids must be
    separators whose steps include the matching step. Never touches the network; raises
    ListsNotInstalled when the catalog can't be built offline.
    """
    shape = custom_sep_shape_error(custom_sep)
    if shape:
        return shape
    separators = catalog(allow_network=False)["separators"]
    for step in _STEPS:
        model_id = custom_sep[step]
        info = separators.get(model_id)
        if info is None:
            return f"custom_sep.{step}: {model_id!r} is not a separator model in models.catalog"
        if step not in info["steps"]:
            fits = ", ".join(info["steps"]) or "no step"
            return f"custom_sep.{step}: {model_id!r} ({info['name']}) does not fit the {step} step (it fits: {fits})"
    return None


def dereverb_error(model_id) -> str | None:
    """
    Why model_id can't be job.run's de-reverb model, or None when it can: it must be a separator
    that fits the dereverb step. Never touches the network; raises ListsNotInstalled when the
    catalog can't be built offline.
    """
    if not isinstance(model_id, str) or not model_id:
        return "dereverb must be a model id, or null to turn de-reverb off"
    info = catalog(allow_network=False)["separators"].get(model_id)
    if info is None:
        return f"dereverb: {model_id!r} is not a separator model in models.catalog"
    if STEP_DEREVERB not in info["steps"]:
        fits = ", ".join(info["steps"]) or "no step"
        return f"dereverb: {model_id!r} ({info['name']}) is not a de-reverb model (it fits: {fits})"
    return None


# ---------------------------------------------------------------------------
# Which step a separator model fits (a heuristic on audio-separator's names and stems)
_STEPS = (STEP_VOCALS, STEP_KARAOKE)
# The dry output of a de-reverb / de-echo model, as audio-separator labels it (lower case)
DRY_STEMS = ("no reverb", "noreverb", "no_reverb", "dry", "no echo", "noecho", "no_echo")
_KARAOKE = re.compile(r"karaoke|kara|bve", re.I)
# Models that take reverb or echo off a voice. Unknown stems are trusted by name only.
_DEREVERB = re.compile(r"de-?reverb|deverb|de-?echo|reverb.?hq", re.I)
# Models that separate something other than the voice from the music
_NOT_VOCALS = re.compile(
    r"reverb|echo|denoise|crowd|drum|bass|guitar|piano|wind|aspiration|bleed(?!less)|(?<![a-z])(?:fe)?male",
    re.I,
)
# Names of vocal / instrumental models whose stems audio-separator doesn't list
# ("Kim" and "Big Beta" are fine-tunes of Kimberley Jensen's vocal Mel-RoFormer)
_VOCAL_HINT = re.compile(r"vocal|inst|kim|big.?beta", re.I)
_NAME_PREFIX = re.compile(r"^[^:|]*:\s*")


def _is_vip(friendly_name: str) -> bool:
    """
    UVR's VIP models ("... Model VIP: ..."), meant for Anjok07's paying subscribers. They come from
    a separate repo where some files are gone (404), so the catalog leaves them all out.
    audio-separator marks them the same way (`"VIP" in model_friendly_name`).
    """
    return "VIP" in friendly_name


def display_name(friendly_name: str) -> str:
    """audio-separator's display name without its "<Arch> Model[ VIP]: " prefix."""
    return _NAME_PREFIX.sub("", friendly_name, count=1).strip() or friendly_name


def classify_steps(name: str, filename: str, stems: list[str]) -> list[str]:
    """
    The Custom-mode steps a model fits, from its name, filename and lower-case stems:
    - karaoke / BVE models → ["karaoke"] (they split a vocal track into lead and the rest);
    - de-reverb / de-echo models → ["dereverb"] when one known stem is the dry one (DRY_STEMS),
      or the stems are unknown and the name says so;
    - anything else for reverb, echo, noise, crowd, single instruments, aspiration, bleed,
      male/female → [];
    - known stems: exactly two, one of them "vocals" → ["vocals"]; anything else (multi-stem) → [];
    - unknown stems: vocal / instrumental models by name → ["vocals"], the rest → [].
    """
    text = f"{name} {filename}"
    if _KARAOKE.search(text):
        return [STEP_KARAOKE]
    if _DEREVERB.search(text):
        dry = [s for s in stems if s in DRY_STEMS]
        if (len(stems) == 2 and len(dry) == 1) or not stems:
            return [STEP_DEREVERB]
        return []
    if _NOT_VOCALS.search(text):
        return []
    if stems:
        return [STEP_VOCALS] if len(stems) == 2 and "vocals" in stems else []
    return [STEP_VOCALS] if _VOCAL_HINT.search(text) else []


def _separator_info(arch: str, friendly_name: str, info: dict) -> dict:
    stems = [str(s).lower() for s in info.get("stems") or []]
    sdr = {}
    for stem, score in (info.get("scores") or {}).items():
        value = score.get("SDR") if isinstance(score, dict) else None
        if isinstance(value, (int, float)):
            sdr[str(stem).lower()] = float(value)
    name = display_name(friendly_name)
    return {
        "name": name,
        "arch": arch,
        "stems": stems,
        "sdr": sdr,
        "steps": classify_steps(name, info["filename"], stems),
    }


def _separator_size_mb(model_id: str) -> int:
    """0 when unknown. Our own models list their exact sizes."""
    local = LOCAL_SEPARATORS.get(model_id)
    if local is not None:
        return math.ceil(sum(f.size for f in local.files) / 1024**2)
    return SIZES_MB.get(model_id, 0)


def _build_catalog(allow_network: bool) -> dict:
    separators, sep_files, list_files = _separator_files(allow_network)
    for model_id, local in LOCAL_SEPARATORS.items():
        info = {"filename": model_id, "stems": local.stems}
        separators[model_id] = _separator_info(local.arch, local.name, info)
        sep_files[model_id] = [_file(f.url, f.name, f.size, f.sha256) for f in local.files]
    for model_id in HIDDEN & set(sep_files):
        # Someone who already has it can still use or delete it
        if not os.path.isfile(_local(sep_files[model_id][0]["path"])):
            del separators[model_id], sep_files[model_id]
    missing_presets = set(separator_models()) - set(sep_files)
    if missing_presets:
        raise ValueError(f"the installed audio-separator doesn't list {sorted(missing_presets)}")
    duet_model_ids = frozenset(DUET_MODELS.values())
    models = {}
    for model_id, files in sep_files.items():
        sep = separators[model_id]
        entry = {
            "name": sep["name"],
            "arch": sep["arch"],
            "size_mb": _separator_size_mb(model_id),
            "files": files,
        }
        if sep["steps"]:
            entry["role"] = sep["steps"][0]
        elif model_id in duet_model_ids:
            entry["role"] = "duet"
        models[model_id] = entry
    models[SEPARATOR_LISTS] = {
        "name": "audio-separator model lists",
        "arch": "Catalog",
        "role": "sep_lists",
        "size_mb": 1,
        "files": list_files,
    }
    for size, info in GAME_MODEL_VARIANTS.items():
        models[f"game:{size}"] = {
            "name": f"GAME {size}",
            "arch": "ONNX",
            "role": "transcription",
            "size_mb": _SIZE_MB[f"game:{size}"],
            "files": [_file(info["url"], game_zip_name(size), info["size"], info["sha256"])],
            "unpacked_dirs": [info["folder"]],
        }
    from beat_this.inference import CHECKPOINT_URL

    models["beat_this"] = {
        "name": "beat_this",
        "arch": "PyTorch",
        "role": "beat_detection",
        "size_mb": _SIZE_MB["beat_this"],
        "files": [
            _file(
                f"{CHECKPOINT_URL}/final0.ckpt",
                _relative(BEAT_THIS_CHECKPOINT, MODEL_DIR),
                _BEAT_THIS_SIZE,
                _BEAT_THIS_SHA256,
            )
        ],
    }
    models[backing_dettato.DETTATO_MODEL_ID] = {
        "name": "Dettato",
        "arch": "PyTorch",
        "role": "harmony_transcription",
        "size_mb": _SIZE_MB[backing_dettato.DETTATO_MODEL_ID],
        "files": backing_dettato.catalog_files(),
    }
    from .lyric_pipeline import PINYIN_ASR_DIRNAME, ROMAJI_ASR_DIRNAME, TIFA_DIRNAME

    models["lyric:tifa"] = {
        "name": "TiFA 1.0",
        "arch": "PyTorch / ONNX",
        "role": "lyric_align",
        "size_mb": _SIZE_MB["lyric:tifa"],
        "files": [_file(_LYRIC_TIFA_URL, _LYRIC_TIFA_ZIP, *_LYRIC_CHECKS["tifa"])],
        "unpacked_dirs": [TIFA_DIRNAME],
    }
    models["lyric:pinyin_asr"] = {
        "name": "PinyinASR",
        "arch": "ONNX",
        "role": "lyric_asr",
        "size_mb": _SIZE_MB["lyric:pinyin_asr"],
        "files": [_file(f"{_XIANTAIDU}/PinyinASR/releases/download/v1.0.0/model_onnx.zip", "pinyinASR.zip", *_LYRIC_CHECKS["pinyin"])],
        "unpacked_dirs": [PINYIN_ASR_DIRNAME],
    }
    models["lyric:romaji_asr"] = {
        "name": "RomajiASR",
        "arch": "ONNX",
        "role": "lyric_asr",
        "size_mb": _SIZE_MB["lyric:romaji_asr"],
        "files": [_file(f"{_XIANTAIDU}/RomajiASR/releases/download/v1.0.0/model_onnx.zip", "romajiASR.zip", *_LYRIC_CHECKS["romaji"])],
        "unpacked_dirs": [ROMAJI_ASR_DIRNAME],
    }
    kashi = f"{_XIANTAIDU}/kashi-g2p/releases/download/v1.1.0"
    models["lyric:kashi_g2p"] = {
        "name": "kashi-g2p (ONNX)",
        "arch": "ONNX",
        "role": "lyric_g2p",
        "size_mb": _SIZE_MB["lyric:kashi_g2p"],
        "files": [
            _file(f"{kashi}/model.onnx", "kashi-g2p-onnx/model.onnx", *_LYRIC_CHECKS["kashi_model"]),
            _file(f"{kashi}/lexicon.txz", "kashi-g2p-onnx/lexicon.txz", *_LYRIC_CHECKS["kashi_lexicon"]),
        ],
    }
    return {
        "sep_modes": {mode: [info["stage1"], info["stage2"]] for mode, info in SEP_MODES.items()},
        "dereverb_tiers": {tier: dict(models) for tier, models in DEREVERB_TIERS.items()},
        "game_sizes": {size: [f"game:{size}"] for size in GAME_MODEL_VARIANTS},
        "lyric_models": {k: list(v) for k, v in _LYRIC_MODELS.items()},
        "duet_models": {mode: [model_id] for mode, model_id in DUET_MODELS.items()},
        "shared": _shared(),
        "models": models,
        "separators": separators,
    }


def _file(url, path, size=None, sha256=None, mirrors=()) -> dict:
    """One file to download. `mirrors` serve the same file; the app tries them when `url` fails."""
    return {"url": url, "mirrors": list(mirrors), "path": path, "size": size, "sha256": sha256}


def _relative(path: str, root: str) -> str:
    return os.path.relpath(path, root).replace(os.sep, "/")


def _separator_files(allow_network: bool) -> tuple[dict[str, dict], dict[str, list[dict]], list[dict]]:
    """
    Run audio-separator's own model list and download lookup without downloading. Returns
    ({model filename: SeparatorInfo}, {model filename: its files}, the JSON list files every
    model load reads).
    """
    from audio_separator.separator import Separator

    with tempfile.TemporaryDirectory(prefix="vopre_catalog_") as scratch:
        # A Separator without __init__ (which would set up torch devices): the lookup methods only
        # need these attributes. Its "model folder" is a scratch copy, so nothing is written to MODEL_DIR.
        stub = Separator.__new__(Separator)
        stub.logger = logging.getLogger("vopre_sidecar.models")
        stub.model_file_dir = scratch
        stub._model_checksums = None
        stub.model_is_uvr_vip = False
        stub.model_friendly_name = None
        checksums = stub.get_model_checksums()

        lists: dict[str, dict] = {}
        recorded: list[dict] = []
        need_content = {"value": True}

        def list_file(url, output_path, verify_checksum=False):
            name = _relative(output_path, scratch)
            lists.setdefault(name, _file(url, name, sha256=checksums.get(posixpath.basename(name))))
            if os.path.isfile(output_path):
                return
            installed = _local(name)
            if os.path.isfile(installed):
                shutil.copyfile(installed, output_path)
            elif need_content["value"]:
                # The lookup itself reads this list (download_checks.json); see the module docstring
                if not allow_network:
                    raise ListsNotInstalled(name)
                _fetch_to(url, output_path)
            else:
                # Only its URL matters here: the hash lookup below is expected to find nothing
                with open(output_path, "w", encoding="utf-8") as f:
                    f.write("{}")

        def model_file(urls, output_path):
            # audio-separator tries these in order; the first is the one it prefers, the rest mirror it
            name = _relative(output_path, scratch)
            sha256 = checksums.get(posixpath.basename(name))
            recorded.append(_file(urls[0], name, sha256=sha256, mirrors=urls[1:]))

        stub.download_file_if_not_exists = list_file
        stub.download_file_from_first_available = model_file
        stub.get_model_hash = lambda _path: ""

        # Reads download_checks.json (the one list whose content matters) plus the bundled lists.
        # download_model_files calls it again for every model; one parse is enough.
        groups = Separator.list_supported_model_files(stub)
        stub.list_supported_model_files = lambda: groups
        need_content["value"] = False

        separators: dict[str, dict] = {}
        files: dict[str, list[dict]] = {}
        skipped: set[str] = set()
        hash_lists_seen = False
        for arch, entries in groups.items():
            for friendly_name, info in entries.items():
                filename = info["filename"]
                if filename in separators or filename in skipped:
                    continue  # listed twice (UVR's list and audio-separator's); load_model takes the first
                if _is_vip(friendly_name):
                    skipped.add(filename)
                    continue
                recorded.clear()
                _, _, found_name, model_path, yaml_config = Separator.download_model_files(stub, filename)
                if found_name != friendly_name:
                    # Another model lists this file among its own; load_model would load that one
                    logging.getLogger(__name__).warning("skipping %s: resolves to %s", filename, found_name)
                    continue
                if not hash_lists_seen and yaml_config is None and not model_path.lower().endswith(".yaml"):
                    # load_model looks MDX / VR parameters up by hash in UVR's model-data lists. The
                    # hash lookup is expected to find nothing here; only the lists' URLs matter.
                    hash_lists_seen = True
                    try:
                        Separator.load_model_data_using_hash(stub, model_path)
                    except ValueError:
                        pass
                separators[filename] = _separator_info(arch, friendly_name, info)
                files[filename] = list(recorded)
    return separators, files, list(lists.values())


def _fetch_to(url: str, path: str) -> None:
    import requests

    response = requests.get(url, timeout=30)
    response.raise_for_status()
    with open(path, "wb") as f:
        f.write(response.content)

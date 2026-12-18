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
"""

from __future__ import annotations

import logging
import os
import posixpath
import shutil
import tempfile
import threading

from .config import BEAT_THIS_CHECKPOINT, DEREVERB_MODEL_NAME, MODEL_DIR, SEP_MODES
from .game_engine import GAME_MODEL_VARIANTS, game_zip_name, is_game_model_installed

# Approximate download sizes (MB), only for "about 1.2 GB" hints before a download
_SIZE_MB = {
    "Kim_Vocal_2.onnx": 67,
    "UVR_MDXNET_KARA_2.onnx": 53,
    "model_bs_roformer_ep_317_sdr_12.9755.ckpt": 610,
    "mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt": 871,
    DEREVERB_MODEL_NAME: 213,
    "beat_this": 77,
    "game:small": 44,
    "game:medium": 171,
    "game:large": 345,
}

# The small JSON lists audio-separator reads when it loads a model (see the module docstring)
SEPARATOR_LISTS = "audio-separator:lists"

# final0: trained on all data except GTZAN, seed 0; what beat_this uses by default.
# Size and SHA-256 of the file served at CHECKPOINT_URL/final0.ckpt (beat_this 1.1.0).
_BEAT_THIS_SIZE = 81058141
_BEAT_THIS_SHA256 = "8c328b45f59d8dd3dff219253ff6a8d6482be57d0133a29140e2febbf8eb8331"

_DOWNLOAD_CHECKS = "download_checks.json"

_lock = threading.Lock()
_cached: dict | None = None


class ListsNotInstalled(Exception):
    """download_checks.json isn't in the models folder and fetching it wasn't allowed."""


def separator_models() -> list[str]:
    """Every audio-separator model the engine loads: both stages of each quality, and de-reverb."""
    ids = [m for info in SEP_MODES.values() for m in (info["stage1"], info["stage2"])]
    return list(dict.fromkeys([*ids, DEREVERB_MODEL_NAME]))


def catalog(allow_network: bool = True) -> dict:
    """The `models.catalog` result (see ModelCatalog in crates/vopre-protocol). Built once per process."""
    global _cached
    with _lock:
        if _cached is None:
            _cached = _build_catalog(allow_network)
        return _cached


def required(sep_mode: str | None, game_size: str) -> list[str]:
    """Model ids a job needs, in download order. sep_mode=None: no separation (MIDI from cached stems)."""
    ids = []
    if sep_mode is not None:
        info = SEP_MODES[sep_mode]
        ids += [info["stage1"], info["stage2"]]
    ids.append(f"game:{game_size}")
    ids += _shared()
    return list(dict.fromkeys(ids))


def missing(ids: list[str]) -> list[str]:
    """The ids whose files aren't all in the models folder. Never touches the network."""
    try:
        files = {model_id: spec["files"] for model_id, spec in catalog(allow_network=False)["models"].items()}
    except ListsNotInstalled:
        # Without UVR's list the exact files are unknown, but audio-separator can't load anything either
        files = None
    result = []
    for model_id in ids:
        if model_id.startswith("game:"):
            present = is_game_model_installed(MODEL_DIR, model_id[5:])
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
    return [SEPARATOR_LISTS, DEREVERB_MODEL_NAME, "beat_this"]


def _local(rel_path: str) -> str:
    return os.path.join(MODEL_DIR, *rel_path.split("/"))


def _build_catalog(allow_network: bool) -> dict:
    sep_files, list_files = _separator_files(separator_models(), allow_network)
    models = {model_id: {"size_mb": _SIZE_MB.get(model_id, 0), "files": files} for model_id, files in sep_files.items()}
    models[SEPARATOR_LISTS] = {"size_mb": 1, "files": list_files}
    for size, info in GAME_MODEL_VARIANTS.items():
        models[f"game:{size}"] = {
            "size_mb": _SIZE_MB[f"game:{size}"],
            "files": [_file(info["url"], game_zip_name(size), info["size"], info["sha256"])],
        }
    from beat_this.inference import CHECKPOINT_URL

    models["beat_this"] = {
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
    return {
        "sep_modes": {mode: [info["stage1"], info["stage2"]] for mode, info in SEP_MODES.items()},
        "game_sizes": {size: [f"game:{size}"] for size in GAME_MODEL_VARIANTS},
        "shared": _shared(),
        "models": models,
    }


def _file(url, path, size=None, sha256=None) -> dict:
    return {"url": url, "path": path, "size": size, "sha256": sha256}


def _relative(path: str, root: str) -> str:
    return os.path.relpath(path, root).replace(os.sep, "/")


def _separator_files(model_filenames: list[str], allow_network: bool) -> tuple[dict[str, list[dict]], list[dict]]:
    """
    Run audio-separator's own download lookup without downloading. Returns
    ({model filename: its files}, the JSON list files every model load reads).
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
            # audio-separator tries these in order; the first is the one it prefers
            name = _relative(output_path, scratch)
            recorded.append(_file(urls[0], name, sha256=checksums.get(posixpath.basename(name))))

        stub.download_file_if_not_exists = list_file
        stub.download_file_from_first_available = model_file
        stub.get_model_hash = lambda _path: ""

        result = {}
        for filename in model_filenames:
            recorded.clear()
            need_content["value"] = True
            _, _, _, model_path, yaml_config = Separator.download_model_files(stub, filename)
            if yaml_config is None and not model_path.lower().endswith(".yaml"):
                # load_model looks MDX / VR parameters up by hash in UVR's model-data lists
                need_content["value"] = False
                try:
                    Separator.load_model_data_using_hash(stub, model_path)
                except ValueError:
                    pass
            result[filename] = list(recorded)
    return result, list(lists.values())


def _fetch_to(url: str, path: str) -> None:
    import requests

    response = requests.get(url, timeout=30)
    response.raise_for_status()
    with open(path, "wb") as f:
        f.write(response.content)

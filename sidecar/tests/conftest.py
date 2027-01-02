"""Point the sidecar at a scratch data folder before anything imports vopre_sidecar.config."""

import atexit
import os
import shutil
import tempfile
from pathlib import Path

import pytest

_DATA = tempfile.mkdtemp(prefix="vopre_tests_")
atexit.register(shutil.rmtree, _DATA, True)
os.environ["VOPRE_DATA_DIR"] = _DATA
os.environ["VOPRE_MODELS_DIR"] = os.path.join(_DATA, "models")
os.environ["VOPRE_SONGS_DIR"] = os.path.join(_DATA, "songs")


@pytest.fixture(autouse=True)
def _forget_song_folders():
    """Each test starts without the output folders the ones before it wrote to."""
    try:
        os.remove(os.path.join(_DATA, "song_folders.json"))
    except FileNotFoundError:
        pass


@pytest.fixture
def models_dir():
    """An empty models folder with UVR's list in it; the catalog cache is reset around each test."""
    from vopre_sidecar import config, models  # only after the environment above is set

    shutil.rmtree(config.MODEL_DIR, ignore_errors=True)
    os.makedirs(config.MODEL_DIR)
    shutil.copy(Path(__file__).parent / "data" / "download_checks.json", config.MODEL_DIR)
    models._cached = None
    yield Path(config.MODEL_DIR)
    models._cached = None

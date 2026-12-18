"""Point the sidecar at a scratch data folder before anything imports vopre_sidecar.config."""

import atexit
import os
import shutil
import tempfile

_DATA = tempfile.mkdtemp(prefix="vopre_tests_")
atexit.register(shutil.rmtree, _DATA, True)
os.environ["VOPRE_DATA_DIR"] = _DATA
os.environ["VOPRE_MODELS_DIR"] = os.path.join(_DATA, "models")
os.environ["VOPRE_SONGS_DIR"] = os.path.join(_DATA, "songs")

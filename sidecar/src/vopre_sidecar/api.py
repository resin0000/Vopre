"""
The methods the frontend can call. The protocol is described in docs/SIDECAR_PROTOCOL.md;
keep that file and crates/vopre-protocol in step with this one.

Heavy modules (torch, onnxruntime, the pipeline) are imported inside `initialize`, so the
process answers `ping` right away and the import cost shows up as one slow request.
"""

from __future__ import annotations

import os
import platform
import shutil
import tempfile
import threading
import time
from dataclasses import fields

from .i18n import LANGUAGES, set_language
from .rpc import REQUEST_CANCELLED, InvalidParams, Request, RpcError, Server

PROTOCOL_VERSION = 1


def register(server: Server) -> None:
    init_lock = threading.Lock()
    state: dict = {}

    @server.method("ping", requires_init=False)
    def ping(_req: Request):
        return "pong"

    @server.method("initialize", requires_init=False)
    def initialize(req: Request):
        protocol = req.params.get("protocol")
        if protocol != PROTOCOL_VERSION:
            raise InvalidParams(f"protocol {protocol!r} is not supported; this sidecar speaks {PROTOCOL_VERSION}")
        _apply_language(req.params.get("language"))
        with init_lock:
            if "info" not in state:
                state["info"] = _load_engine()
                server.initialized.set()
        return state["info"]

    @server.method("set_language", requires_init=False)
    def set_language_(req: Request):
        _apply_language(req.params.get("language"))
        return None

    @server.method("models.status")
    def models_status(_req: Request):
        return _models_status()

    @server.method("models.download", exclusive=True)
    def models_download(req: Request):
        from . import model_download

        items = req.params.get("items")
        if not isinstance(items, list) or not all(isinstance(i, str) for i in items):
            raise InvalidParams("items must be a list of model ids (see models.status)")
        unknown = [i for i in items if i not in model_download._SIZE_MB]
        if unknown:
            raise InvalidParams(f"unknown model ids: {unknown}")

        current = {"item": None}
        throttle = _Throttle()

        def on_progress(done, total):
            if throttle.ready(done == total and total > 0):
                req.notify(
                    "models.progress", {"request": req.id, "item": current["item"], "done": done, "total": total}
                )

        try:
            for item in model_download.still_missing(items):
                current["item"] = item
                model_download.download([item], on_progress, req.cancel)
        except model_download.DownloadCancelled:
            raise RpcError(REQUEST_CANCELLED, "cancelled", {"item": current["item"]}) from None
        return _models_status()

    @server.method("songs.list")
    def songs_list(_req: Request):
        from .song_cache import SongPaths, list_cached_songs

        return {"songs": [{"name": n, "dir": SongPaths(n).song_dir} for n in list_cached_songs()]}

    @server.method("job.run", exclusive=True)
    def job_run(req: Request):
        from . import pipeline

        source = req.params.get("source")
        if not isinstance(source, dict) or len(source) != 1 or next(iter(source)) not in ("file", "url", "song"):
            raise InvalidParams('source must be exactly one of {"file": path}, {"url": url}, {"song": name}')
        settings = _midi_settings(pipeline.MidiSettings, req.params.get("midi") or {})

        def progress(fraction, stage):
            req.notify("job.progress", {"request": req.id, "fraction": fraction, "stage": stage})

        temp_dir = tempfile.mkdtemp(prefix="vopre_job_")
        try:
            if "song" in source:
                return pipeline.run_midi_only_pipeline(source["song"], settings, temp_dir, progress, req.cancel)
            source_file = source.get("file")
            if source_file is not None and not os.path.isfile(source_file):
                raise InvalidParams(f"file not found: {source_file}")
            return pipeline.run_full_pipeline(
                source.get("url"),
                source_file,
                req.params.get("sep_mode", "fast"),
                bool(req.params.get("reuse_stem_cache", True)),
                settings,
                temp_dir,
                progress,
                req.cancel,
            )
        except pipeline.PipelineCancelled as exc:
            raise RpcError(REQUEST_CANCELLED, "cancelled", {"after_stage": exc.stage}) from None
        finally:
            shutil.rmtree(temp_dir, ignore_errors=True)

    @server.method("shutdown", requires_init=False)
    def shutdown(_req: Request):
        server.stop()
        return None


def _apply_language(code):
    if code is not None and not set_language(code):
        raise InvalidParams(f"language must be one of {sorted(LANGUAGES)}")


def _load_engine() -> dict:
    """Import the heavy stack once and describe the machine."""
    started = time.monotonic()
    from . import config, pipeline  # noqa: F401  (pipeline pulls in every model library)
    from .runtime_env import CPU_THREADS

    torch_version = config.torch.__version__ if config.HAS_TORCH else None
    return {
        "protocol": PROTOCOL_VERSION,
        # The interpreter's own pid: on Windows the venv's python.exe is a launcher with another pid
        "pid": os.getpid(),
        "sidecar_version": os.environ.get("VOPRE_SIDECAR_VERSION", "dev"),
        "python": platform.python_version(),
        "torch": torch_version,
        "onnxruntime": config.ort.__version__,
        "device": {"status": config.DEVICE_STATUS, "use_gpu": config.USE_GPU, "gpu_name": config.GPU_NAME},
        "cpu_threads": CPU_THREADS,
        "paths": {"data": config.APP_HOME, "models": config.MODEL_DIR, "songs": config.BASE_OUTPUT_DIR},
        "load_seconds": round(time.monotonic() - started, 2),
    }


def _models_status() -> dict:
    from . import config, game_engine, model_download

    def item(model_id):
        return {
            "id": model_id,
            "installed": not model_download.still_missing([model_id]),
            "size_mb": model_download._SIZE_MB.get(model_id, 0),
        }

    return {
        "sep_modes": {mode: [item(info["stage1"]), item(info["stage2"])] for mode, info in config.SEP_MODES.items()},
        "game_sizes": {size: [item(f"game:{size}")] for size in game_engine.GAME_MODEL_VARIANTS},
        "shared": [item(config.DEREVERB_MODEL_NAME), item("beat_this")],
    }


def _midi_settings(cls, raw: dict):
    if not isinstance(raw, dict):
        raise InvalidParams("midi must be an object")
    allowed = {f.name for f in fields(cls)}
    unknown = set(raw) - allowed
    if unknown:
        raise InvalidParams(f"unknown midi settings: {sorted(unknown)}; allowed: {sorted(allowed)}")
    return cls(**raw)


class _Throttle:
    """At most one progress message per interval, plus the final one."""

    def __init__(self, interval=0.1):
        self.interval = interval
        self.last = 0.0

    def ready(self, force=False):
        now = time.monotonic()
        if force or now - self.last >= self.interval:
            self.last = now
            return True
        return False

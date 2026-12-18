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
from .rpc import MODELS_MISSING, REQUEST_CANCELLED, InvalidParams, Request, RpcError, Server

PROTOCOL_VERSION = 2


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

    @server.method("models.catalog")
    def models_catalog(_req: Request):
        from . import models

        return models.catalog()

    @server.method("songs.list")
    def songs_list(_req: Request):
        from .song_cache import SongPaths, list_cached_songs

        return {"songs": [{"name": n, "dir": SongPaths(n).song_dir} for n in list_cached_songs()]}

    @server.method("job.run", exclusive=True)
    def job_run(req: Request):
        from . import config, game_engine, models, pipeline

        source = req.params.get("source")
        if not isinstance(source, dict) or len(source) != 1 or next(iter(source)) not in ("file", "url", "song"):
            raise InvalidParams('source must be exactly one of {"file": path}, {"url": url}, {"song": name}')
        settings = _midi_settings(pipeline.MidiSettings, req.params.get("midi") or {})
        sep_mode = req.params.get("sep_mode", "fast")
        if sep_mode not in config.SEP_MODES:
            raise InvalidParams(f"sep_mode must be one of {sorted(config.SEP_MODES)}")
        if settings.game_model_size not in game_engine.GAME_MODEL_VARIANTS:
            raise InvalidParams(f"midi.game_model_size must be one of {sorted(game_engine.GAME_MODEL_VARIANTS)}")
        lacking = models.missing(models.required(None if "song" in source else sep_mode, settings.game_model_size))
        if lacking:
            raise RpcError(MODELS_MISSING, f"models not installed: {', '.join(lacking)}", {"missing": lacking})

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
                sep_mode,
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


def _midi_settings(cls, raw: dict):
    if not isinstance(raw, dict):
        raise InvalidParams("midi must be an object")
    allowed = {f.name for f in fields(cls)}
    unknown = set(raw) - allowed
    if unknown:
        raise InvalidParams(f"unknown midi settings: {sorted(unknown)}; allowed: {sorted(allowed)}")
    return cls(**raw)

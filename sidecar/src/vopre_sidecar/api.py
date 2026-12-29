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
import sys
import tempfile
import threading
import time
import traceback
from dataclasses import fields

from .i18n import LANGUAGES, in_each_language, set_language, tr
from .rpc import INTERNAL_ERROR, MODELS_MISSING, REQUEST_CANCELLED, InvalidParams, Request, RpcError, Server
from .user_errors import as_user_error, require_free_space

PROTOCOL_VERSION = 5


def _number(params, name, default, kind):
    """A numeric param: missing means `default`; anything that isn't a number is InvalidParams."""
    value = params.get(name, default)
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise InvalidParams(f"{name} must be a number, got {value!r}")
    if value != value or value in (float("inf"), float("-inf")):
        raise InvalidParams(f"{name} must be a finite number, got {value!r}")
    return kind(value)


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
        from .song_library import saved_songs

        return {"songs": [song.describe() for song in saved_songs()]}

    @server.method("songs.info")
    def songs_info(req: Request):
        from .preview import saved_bpm, saved_key, saved_lead_in, saved_tracks
        from .song_cache import can_redo, marked_backing_voices
        from .song_delete import can_delete

        song = _listed_song(req.params.get("name"), req.params.get("dir"))
        paths, owns_cache = song.paths, song.owns_cache
        lead_in, key = saved_lead_in(paths, owns_cache), saved_key(paths, owns_cache)
        known = {
            "lead_in_sec": lead_in,
            "key": None if key is None else in_each_language(lambda: key.label),
            "backing_voices": marked_backing_voices(paths),
        }
        has_main, has_backing = song.has(paths.main_mid), song.has(paths.backing_mid)
        return {
            "dir": paths.song_dir,
            "bpm": saved_bpm(paths),
            "can_delete": can_delete(paths),
            "can_redo": can_redo(paths),
            "has_midi": has_main or has_backing,
            "has_main_midi": has_main,
            "has_backing_midi": has_backing,
            **{name: value for name, value in known.items() if value is not None},
            "preview": saved_tracks(paths, owns_cache, lead_in),
        }

    @server.method("songs.delete", exclusive=True)
    def songs_delete(req: Request):
        from .song_delete import SongDeleteError, delete_song
        from .song_library import working

        name, song_dir = req.params.get("name"), req.params.get("dir")
        if not isinstance(name, str) or not isinstance(song_dir, str):
            raise InvalidParams("name and dir must be strings")
        try:
            with working():
                song = _listed_song(name, song_dir, tidy=False)
                return {"kept": delete_song(song.name, song.dir)}
        except SongDeleteError as exc:
            raise RpcError(INTERNAL_ERROR, str(exc)) from exc

    @server.method("job.run", exclusive=True)
    def job_run(req: Request):
        from .song_library import working

        with working():
            return run_job(req)

    def run_job(req: Request):
        from . import config, game_engine, models, pipeline

        source = _source(req.params.get("source"))
        mode = str(req.params.get("mode", "separate")).strip().lower()
        if mode not in ("separate", "mmo"):
            raise InvalidParams(f"mode must be 'separate' or 'mmo', got {mode!r}")
        run_main_midi = bool(req.params.get("run_main_midi", True)) if mode == "separate" else False
        run_backing_midi = bool(req.params.get("run_backing_midi", True)) if mode == "separate" else False
        mmo_backing_gain_db = _number(req.params, "mmo_backing_gain_db", 0.0, float)
        mmo_format = str(req.params.get("mmo_format", "wav")).strip().lower()
        if mmo_format not in ("wav", "flac", "mp3"):
            raise InvalidParams(f"mmo_format must be 'wav', 'flac', or 'mp3', got {mmo_format!r}")
        use_gpu_pref = bool(req.params.get("use_gpu", True))
        gpu_limit_pct = max(25, min(100, _number(req.params, "gpu_limit_pct", 100, int)))

        settings = _midi_settings(pipeline.MidiSettings, req.params.get("midi") or {})
        sep_mode = req.params.get("sep_mode", "fast")
        sep_modes = [*config.SEP_MODES, "custom"]
        if sep_mode not in sep_modes:
            raise InvalidParams(f"sep_mode must be one of {sorted(sep_modes)}")
        if settings.game_model_size not in game_engine.GAME_MODEL_VARIANTS:
            raise InvalidParams(f"midi.game_model_size must be one of {sorted(game_engine.GAME_MODEL_VARIANTS)}")
        custom_sep = req.params.get("custom_sep")
        if "song" in source:
            sep_mode = custom_sep = None  # MIDI/MMO only, from the stems cached before
        elif sep_mode == "custom":
            custom_sep = _custom_sep(models, custom_sep)
        else:
            custom_sep = None
        # Missing: the default model (as before de-reverb was optional); null: off
        dereverb = req.params.get("dereverb", config.DEFAULT_DEREVERB)
        if mode == "mmo" or not run_main_midi:
            dereverb = None
        elif dereverb is not None:
            dereverb = _dereverb(models, dereverb)
        lyric_raw = req.params.get("lyric")
        needed = models.required(
            sep_mode,
            settings.game_model_size,
            custom_sep,
            dereverb,
            mode=mode,
            run_main_midi=run_main_midi,
            run_backing_midi=run_backing_midi,
        )
        # Lyrics work without MIDI too: then only 08_Lyrics.txt is written (alignment needs the main MIDI).
        if mode == "separate" and isinstance(lyric_raw, dict) and lyric_raw.get("enabled"):
            from .lyric_mapping import LyricOptions

            lang = str(lyric_raw.get("language") or "ja").strip().lower()
            if lang not in ("zh", "ja"):
                raise InvalidParams(f"lyric.language must be 'zh' or 'ja', got {lang!r}")
            inc_rom = bool(lyric_raw.get("include_romanization", False))
            out_mode = ("pinyin" if lang == "zh" else "romaji") if inc_rom else ("hanzi" if lang == "zh" else "kana")
            settings.lyric_options = LyricOptions(
                enabled=True,
                language=lang,
                output_mode=out_mode,
                reference_lyrics=str(lyric_raw.get("reference_lyrics") or ""),
            )
            if run_main_midi:
                needed.extend(models.lyric_required(lang))
            elif inc_rom and lang == "ja" and settings.lyric_options.reference_lyrics.strip():
                needed.append("lyric:kashi_g2p")  # Japanese romaji readings for the text file
        lacking = models.missing(list(dict.fromkeys(needed)))
        if lacking:
            raise RpcError(MODELS_MISSING, f"models not installed: {', '.join(lacking)}", {"missing": lacking})

        about = {}  # which song this is, from the moment it is known

        def on_song(name, song_dir):
            about.update(song=name, song_dir=song_dir)

        def progress(fraction, stage, step_fraction=None):
            req.notify(
                "job.progress",
                {"request": req.id, "fraction": fraction, "stage": stage, "step_fraction": step_fraction, **about},
            )

        output_dir = req.params.get("output_dir")
        if output_dir is not None:
            if not isinstance(output_dir, str) or not output_dir.strip():
                raise InvalidParams("output_dir must be a non-empty path string")
            output_dir = output_dir.strip()

        reuse_stem_cache = bool(req.params.get("reuse_stem_cache", True))
        keep_video = bool(req.params.get("keep_video", False))
        simplify_title = bool(req.params.get("simplify_title", True))
        temp_dir = tempfile.mkdtemp(prefix="vopre_job_")
        try:
            require_free_space(temp_dir, output_dir or _default_output_dir(source))
            source_file = source.get("file")
            if source_file is not None and not os.path.isfile(source_file):
                raise InvalidParams(f"file not found: {source_file}")
            inst_file = req.params.get("inst_file")
            if inst_file is not None:
                if not isinstance(inst_file, str) or not os.path.isfile(inst_file):
                    raise InvalidParams(f"inst_file not found: {inst_file}")
            inst_url = req.params.get("inst_url")
            if inst_url is not None:
                if not isinstance(inst_url, str) or not inst_url.strip().lower().startswith(("http://", "https://")):
                    raise InvalidParams(f"inst_url must be an http(s) link: {inst_url}")
                if inst_file is not None:
                    raise InvalidParams("give inst_file or inst_url, not both")
                inst_url = inst_url.strip()
            if mode == "mmo":
                return pipeline.run_mmo_pipeline(
                    source.get("url"),
                    source_file,
                    source.get("song"),
                    sep_mode,
                    temp_dir,
                    progress,
                    req.cancel,
                    custom_sep=custom_sep,
                    inst_file=inst_file,
                    inst_url=inst_url,
                    output_dir=output_dir,
                    backing_gain_db=mmo_backing_gain_db,
                    mmo_format=mmo_format,
                    use_gpu_pref=use_gpu_pref,
                    gpu_limit_pct=gpu_limit_pct,
                    reuse_stem_cache=reuse_stem_cache,
                    keep_video=keep_video,
                    simplify_title=simplify_title,
                    song_dir=source.get("dir"),
                    on_song=on_song,
                )
            if "song" in source:
                return pipeline.run_midi_only_pipeline(
                    source["song"],
                    settings,
                    temp_dir,
                    progress,
                    req.cancel,
                    dereverb=dereverb,
                    output_dir=output_dir,
                    run_main_midi=run_main_midi,
                    run_backing_midi=run_backing_midi,
                    use_gpu_pref=use_gpu_pref,
                    gpu_limit_pct=gpu_limit_pct,
                    song_dir=source.get("dir"),
                    on_song=on_song,
                )
            return pipeline.run_full_pipeline(
                source.get("url"),
                source_file,
                sep_mode,
                reuse_stem_cache,
                settings,
                temp_dir,
                progress,
                req.cancel,
                custom_sep=custom_sep,
                dereverb=dereverb,
                inst_file=inst_file,
                inst_url=inst_url,
                output_dir=output_dir,
                run_main_midi=run_main_midi,
                run_backing_midi=run_backing_midi,
                use_gpu_pref=use_gpu_pref,
                gpu_limit_pct=gpu_limit_pct,
                keep_video=keep_video,
                on_song=on_song,
                simplify_title=simplify_title,
            )
        except pipeline.PipelineCancelled as exc:
            raise RpcError(REQUEST_CANCELLED, "cancelled", {"after_stage": exc.stage}) from None
        except Exception as exc:
            error = as_user_error(exc)
            if error is None:
                raise
            detail = traceback.format_exc()
            print(f"[sidecar] job.run failed:\n{detail}", file=sys.stderr, flush=True)
            data = {
                "type": type(exc).__name__,
                "traceback": detail,
                "messages": in_each_language(lambda: str(error)),
            }
            raise RpcError(INTERNAL_ERROR, str(error), data) from exc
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


def _default_output_dir(source) -> str:
    """Where a job without `output_dir` writes: a processed song goes back to its own folder (see redo_paths)."""
    from . import config
    from .song_cache import cached_song_paths, is_plain_name

    if "dir" in source:
        return os.path.dirname(os.path.abspath(source["dir"]))
    if is_plain_name(source.get("song")):
        return os.path.dirname(cached_song_paths(source["song"]).song_dir)
    return config.BASE_OUTPUT_DIR


def _source(raw) -> dict:
    """Check job.run's source: one of file, url and song; song may come with the dir it was opened from."""
    problem = 'source must be exactly one of {"file": path}, {"url": url}, {"song": name, "dir"?: path}'
    if not isinstance(raw, dict) or not all(isinstance(value, str) for value in raw.values()):
        raise InvalidParams(problem)
    if set(raw) not in ({"file"}, {"url"}, {"song"}, {"song", "dir"}):
        raise InvalidParams(problem)
    if "dir" in raw and os.path.basename(os.path.abspath(raw["dir"])) != raw["song"]:
        raise InvalidParams("source.dir must be the folder of source.song")
    return raw


def _listed_song(name, song_dir=None, tidy=True):
    """A song of songs.list. Nothing else is accepted, so no path can lead elsewhere."""
    from .song_library import find_song

    problem = f"unknown song: {name!r} in {song_dir!r}" if song_dir else f"unknown song: {name!r}"
    if not isinstance(name, str) or not (song_dir is None or isinstance(song_dir, str)):
        raise InvalidParams(problem)
    song = find_song(name, song_dir, tidy)
    if song is None:
        # Removed since the app listed it: the user reads this one, the log keeps which song it was
        print(f"[sidecar] {problem}", file=sys.stderr, flush=True)
        raise InvalidParams(tr("error.song_not_found"))
    return song


def _custom_sep(models, raw) -> dict:
    """Check job.run's custom_sep against the catalog's separators; returns {"vocals": id, "karaoke": id}."""
    problem = models.custom_sep_shape_error(raw)
    if problem:
        raise InvalidParams(problem)
    try:
        problem = models.custom_sep_error(raw)
    except models.ListsNotInstalled:
        # Without UVR's model list nothing can be checked (or loaded): report the list as missing
        lacking = [models.SEPARATOR_LISTS, *dict.fromkeys([raw["vocals"], raw["karaoke"]])]
        raise RpcError(MODELS_MISSING, f"models not installed: {', '.join(lacking)}", {"missing": lacking}) from None
    if problem:
        raise InvalidParams(problem)
    return {"vocals": raw["vocals"], "karaoke": raw["karaoke"]}


def _dereverb(models, model_id) -> str:
    """Check job.run's dereverb model id against the catalog's separators."""
    if not isinstance(model_id, str) or not model_id:
        raise InvalidParams("dereverb must be a model id, or null to turn de-reverb off")
    try:
        problem = models.dereverb_error(model_id)
    except models.ListsNotInstalled:
        # Can't be checked without UVR's list; the lists (and this model) are reported missing next
        return model_id
    if problem:
        raise InvalidParams(problem)
    return model_id


def _midi_settings(cls, raw: dict):
    if not isinstance(raw, dict):
        raise InvalidParams("midi must be an object")
    allowed = {f.name for f in fields(cls)}
    unknown = set(raw) - allowed
    if unknown:
        raise InvalidParams(f"unknown midi settings: {sorted(unknown)}; allowed: {sorted(allowed)}")
    return cls(**raw)

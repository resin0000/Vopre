# Sidecar protocol (version 2)

The app talks to the Python sidecar with **JSON-RPC 2.0** over the sidecar's stdin/stdout:
one UTF-8 JSON object per line. Implementations:

- Python server: `sidecar/src/vopre_sidecar/rpc.py` (transport) and `api.py` (methods)
- Rust types: `crates/vopre-protocol`; Rust client: `crates/vopre-sidecar`

Change all three together, and bump `PROTOCOL_VERSION` (both sides) on any incompatible change.

## Streams

| Stream | Use |
|---|---|
| stdin | requests and notifications from the app |
| stdout | responses and notifications from the sidecar, **nothing else** |
| stderr | logs, warnings, tracebacks. The app appends them to `<data>/logs/sidecar.log` and shows them in its debug view |

Before importing anything, the sidecar keeps private copies of fd 0 and fd 1 for the protocol,
points fd 1 at stderr and fd 0 at NUL (including the Windows standard handles). So `print()`,
native libraries and child processes such as ffmpeg can neither corrupt the stream nor read from it.

## Lifecycle

1. The app starts `python -m vopre_sidecar` (see `vopre_env::sidecar_command` for the environment).
2. `ping` answers right away. Call `initialize` and **wait for its reply** before anything else:
   it imports torch and the model libraries (3 to 60 s). Other methods answer `NOT_INITIALIZED` until then.
3. `shutdown` replies and exits. The sidecar also exits when stdin closes. On Windows the app holds it
   in a Job Object, so the whole process tree dies with the app even after a crash.

Requests run concurrently on a small thread pool. The **exclusive** method (`job.run`) runs one
at a time: a second call gets `BUSY` right away rather than waiting in a hidden queue.

## Methods

| Method | Before `initialize` | Exclusive | Params | Result |
|---|---|---|---|---|
| `ping` | ✓ | | – | `"pong"` |
| `initialize` | ✓ | | `{protocol: 2, language?: "zhtw"\|"en"\|"ja"}` | engine info, see below |
| `set_language` | ✓ | | `{language}` | `null` |
| `models.catalog` | | | – | every model file and where it comes from, see [Models](#models) |
| `songs.list` | | | – | `{songs: [{name, dir}]}` |
| `job.run` | | ✓ | see below | see below |
| `shutdown` | ✓ | | – | `null` |

`initialize` result:

```json
{"protocol": 2, "pid": 1234, "sidecar_version": "0.1.0+0fea0815", "python": "3.11.18",
 "torch": "2.7.1+cu128", "onnxruntime": "1.24.4",
 "device": {"status": "cuda", "use_gpu": true, "gpu_name": "NVIDIA GeForce RTX 5080"},
 "cpu_threads": 16, "paths": {"data": "…", "models": "…", "songs": "…"}, "load_seconds": 2.8}
```

`device.status` is `cuda`, `cpu_build` (the CPU build was installed on purpose) or `no_gpu`
(CUDA build but no usable GPU, often an old driver). `language` sets the language of text the
sidecar writes (Song Info, `summary_md`, error messages). UI text belongs to the app.

`job.run` params:

```json
{"source": {"file": "D:/song.flac"},
 "sep_mode": "fast",
 "reuse_stem_cache": true,
 "midi": {"game_model_size": "small", "auto_backing_voices": true, "backing_voices": 2,
          "manual_bpm": 0, "quantize_strength": 0.5, "export_formats": ["dawproject", "rpp", "musicxml"]}}
```

`source` is exactly one of `{"file": path}`, `{"url": youtube_url}` or `{"song": folder_name}`.
The last one redoes the MIDI from cached stems. The result holds `song`, `song_dir`, `reused_stems`,
`summary_md`, `zip`, `bpm`, `key`, `pad_sec`, `backing_voices`,
`stems: {instrumental, main_vocal, backing_vocal}` and `midi: {main_vocal, backing_vocal}`, all as absolute paths.
Audio never travels over the protocol, only paths in the data folder.

Before any work, `job.run` checks that the models it needs are in the models folder: the
`sep_mode` pair (not for `{"song": …}`, which reuses cached stems), `game:<game_model_size>` and
`shared`. If any is missing it fails with `MODELS_MISSING` and `data: {"missing": [id]}`.

## Models

The sidecar never downloads models (protocol 1 had `models.status`, `models.download` and
`models.progress`; they are gone). The app downloads the files listed by `models.catalog` into
the models folder, then calls `job.run`.

```json
{"sep_modes": {"fast": ["Kim_Vocal_2.onnx", "UVR_MDXNET_KARA_2.onnx"], "quality": ["…", "…"]},
 "game_sizes": {"small": ["game:small"], "medium": ["game:medium"], "large": ["game:large"]},
 "shared": ["audio-separator:lists", "UVR-DeEcho-DeReverb.pth", "beat_this"],
 "models": {
   "Kim_Vocal_2.onnx": {"size_mb": 67, "files": [
     {"url": "https://github.com/nomadkaraoke/python-audio-separator/releases/download/model-configs/Kim_Vocal_2.onnx",
      "path": "Kim_Vocal_2.onnx", "size": null, "sha256": "ce74ef3b…"}]},
   "game:small": {"size_mb": 44, "files": [
     {"url": "https://github.com/openvpi/GAME/releases/download/v1.0.3/GAME-1.0.3-small-onnx.zip",
      "path": "GAME-1.0.3-small-onnx.zip", "size": 45676364, "sha256": "00ba0c64…"}]},
   "…": {}}}
```

- A job needs `sep_modes[sep_mode] + game_sizes[size] + shared` (`ModelCatalog::required` in Rust).
  A model is installed when all its `files` exist.
- `path` is relative to the models folder, with `/` separators. Download to a temporary name
  and rename when complete. `size` and `sha256` are `null` when unknown; check them when given.
  audio-separator checks the SHA-256 of separation models again when it loads them.
- The separation entries come from the installed audio-separator: the sidecar runs its own
  download lookup without downloading, so the list includes everything it would fetch, such as
  RoFormer yaml configs. `audio-separator:lists` holds the small JSON lists it reads on every model
  load (`download_checks.json`, `vr_model_data.json`, `mdx_model_data.json`).
- Building the catalog needs no network once `download_checks.json` is in the models folder.
  Before that (first run) the sidecar fetches that one list (about 30 KB) into memory to work out
  the file list; it writes nothing.
- GAME files are the official release zips; the engine reads them without unpacking. A folder
  unpacked by an older version (`GAME-1.0.3-small-onnx/`) is still used if present.

## Notifications

| Direction | Method | Params |
|---|---|---|
| app → sidecar | `$/cancel` | `{id}`: the request stops after its current step and fails with `REQUEST_CANCELLED` |
| sidecar → app | `job.progress` | `{request, fraction, stage}` |

`stage` values, in order: `probe_source`, `prepare_audio`, `sep_vocals`, `sep_karaoke`,
`dereverb`, `beat_grid`, `analyze_key`, `pad_stems`, `main_midi`, `backing_midi`, `pack_zip`.
The app owns their display text.
Clients must ignore notifications and stage values they don't know.

To stop **now** instead of after the current step, the app kills the process. Every finished
step is cached, so the next run continues from there.

## Errors

| Code | Meaning |
|---|---|
| -32700 / -32600 / -32601 / -32602 | parse error / invalid request / unknown method / bad params |
| -32603 | unexpected failure; `data` = `{type, traceback}` |
| -32001 | `BUSY`: another exclusive job is running |
| -32002 | `NOT_INITIALIZED` |
| -32003 | `MODELS_MISSING`: `job.run` needs models that aren't installed; `data` = `{missing: [id]}` |
| -32800 | `REQUEST_CANCELLED`; `data` = `{after_stage}` |

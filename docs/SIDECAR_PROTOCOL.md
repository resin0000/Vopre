# Sidecar protocol (version 1)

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

Requests run concurrently on a small thread pool. **Exclusive** methods (`job.run`,
`models.download`) run one at a time: a second one gets `BUSY` right away rather than waiting
in a hidden queue.

## Methods

| Method | Before `initialize` | Exclusive | Params | Result |
|---|---|---|---|---|
| `ping` | ✓ | | – | `"pong"` |
| `initialize` | ✓ | | `{protocol: 1, language?: "zhtw"\|"en"\|"ja"}` | engine info, see below |
| `set_language` | ✓ | | `{language}` | `null` |
| `models.status` | | | – | `{sep_modes: {fast: [Item], quality: [Item]}, game_sizes: {small: [Item], …}, shared: [Item]}` with `Item = {id, installed, size_mb}` |
| `models.download` | | ✓ | `{items: [id]}` | same as `models.status` |
| `songs.list` | | | – | `{songs: [{name, dir}]}` |
| `job.run` | | ✓ | see below | see below |
| `shutdown` | ✓ | | – | `null` |

`initialize` result:

```json
{"protocol": 1, "pid": 1234, "sidecar_version": "0.1.0+0fea0815", "python": "3.11.18",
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

## Notifications

| Direction | Method | Params |
|---|---|---|
| app → sidecar | `$/cancel` | `{id}`: the request stops after its current step and fails with `REQUEST_CANCELLED` |
| sidecar → app | `job.progress` | `{request, fraction, stage}` |
| sidecar → app | `models.progress` | `{request, item, done, total}` (bytes of the current item, at most 10 per second) |

`stage` values, in order: `probe_source`, `prepare_audio`, `sep_vocals`, `sep_karaoke`,
`dereverb`, `beat_grid`, `analyze_key`, `pad_stems`, `main_midi`, `backing_midi`, `pack_zip`.
The app owns their display text, including the rotating messages in `assets/i18n/progress_messages.json`.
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
| -32800 | `REQUEST_CANCELLED`; `data` = `{after_stage}` for jobs, `{item}` for downloads |

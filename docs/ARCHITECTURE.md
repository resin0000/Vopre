# Architecture

A native app (Rust) manages one data folder and drives a headless Python **sidecar** that does
the AI work. The app owns everything the user sees (UI, text in five languages, audio preview,
setup); the sidecar only computes.

```text
┌──────────── Vopre app (Rust, one exe, no installer) ─────────────┐
│  vopre-app (nsh UI)                     vopre-cli (dev/test CLI)     │
│        │                                     │                        │
│        ├── vopre-core     app logic without any UI                    │
│        ├── vopre-env      data folder: uv, Python, FFmpeg, models     │
│        └── vopre-sidecar  start process, JSON-RPC client, Job Object  │
│                 │  vopre-protocol: message types                      │
└─────────────────┼────────────────────────────────────────────────────┘
                  │ stdin/stdout: JSON-RPC 2.0, one message per line
                  │ stderr: logs → <data>/logs/sidecar.log + debug view
┌─────────────────┴──── sidecar (python -m vopre_sidecar) ─────────────┐
│ rpc.py → api.py → pipeline.py → separation, beats, key, MIDI, export │
└───────────────────────────────────────────────────────────────────────┘
```

## Repository

```text
Cargo.toml                Rust workspace
crates/
  vopre-protocol/         request/notification types (mirror of sidecar/api.py)
  vopre-sidecar/          spawn + JSON-RPC client; runtime-agnostic (flume channels)
  vopre-env/              data folder, pinned downloads (per-OS code in src/tools/),
                          model downloads, embedded sidecar source, saved data-folder location
  vopre-cli/              dev/test CLI and lifecycle tests
  vopre-core/             app logic without any UI: settings, engine, job, model library, setup
  vopre-app/              the desktop app (nsh, see docs/NSH_APP.md); UI text in locales/*.yml (rust-i18n)
sidecar/                  Python project (pyproject.toml + uv.lock), src/vopre_sidecar/
                          (its own text: src/vopre_sidecar/locales/messages.yml)
docs/SIDECAR_PROTOCOL.md  the protocol
```

## The config file

`vopre.toml` has the data folder (`data_dir`, asked for on the first run, default `~/.vopre`) and the
settings (language, theme, last options, presets). The first of these is used, for reading and
writing (`vopre-env::location`, `vopre-core::config`):

1. With `--data-dir D`: `D/vopre.toml`. `D` is the data folder and the user's own file is left alone.
2. `vopre.toml` next to the executable (beside the bundle on macOS), if it exists. Vopre never
   creates it. A data folder below it is saved as a relative path. macOS may run a downloaded app
   from another place until it is moved, and then the file beside it isn't seen.
3. `%APPDATA%\Vopre\vopre.toml`, `~/Library/Application Support/Vopre/vopre.toml`, or
   `$XDG_CONFIG_HOME/vopre/vopre.toml` (`~/.config`).

Without the line `data_dir` the app asks for the folder again and keeps the settings. A value that
can't be read counts as missing; the file is copied to `vopre.toml.bak` before it is written then.

Up to 1.0.2 the folder was in `vopre.toml` next to the executable or in `~/.vopre`, and the settings
in `<data>/settings.toml`. They are taken over once and stay as they are.

Vopre runs once per user session: a second start shows the window of the first. Not with
`--data-dir`, and debug builds have an app id of their own.

## Models

The sidecar knows which files each model needs and builds the list from audio-separator's own
lookup code (`models.catalog`: URL, path, and SHA-256/size when known), plus the GAME and
beat_this checkpoints. The app downloads them (`vopre-env::download_models`: `.partial` file,
HTTP Range resume, size/SHA-256 check, cancellable). The sidecar never downloads anything;
`job.run` fails with `MODELS_MISSING` if a file is absent.

Which models the quality tiers and duet separation use, which are hidden from the list and their shown
sizes are all in `sidecar/src/vopre_sidecar/model_choices.yml`.

## Data folder

The user picks one folder; nothing else on the system is touched. There are no registry entries
and no PATH changes, and every cache the Python stack would put in the user profile is redirected
here (`TORCH_HOME`, `HF_HOME`, `NUMBA_CACHE_DIR`, `XDG_CACHE_HOME`, `TMP`, uv's
`UV_CACHE_DIR` / `UV_PYTHON_INSTALL_DIR`, `UV_PYTHON_INSTALL_REGISTRY=0`, …).

```text
<data>/
  tools/uv-0.13.17/          pinned, SHA-256 checked
  tools/ffmpeg-9.1/          pinned, SHA-256 checked (Windows: GyanD; macOS/Linux: martin-riedl.de)
  python/                    Python builds downloaded by uv
  cache/                     uv, numba, torch, … caches
  sidecar/<source-hash>/     sidecar source unpacked from the exe
  envs/<cpu|cu128>-<deps-hash>/   Python environment (dependencies only)
  models/  songs/  logs/  tmp/
```

Every step is idempotent and atomic (built in `tmp/`, then renamed), so setup runs on every start
and only does what is missing. A second run takes about 50 ms.

## Python environment

- `sidecar/pyproject.toml` with `uv.lock`. The extras `cpu` and `cu128` conflict with each other
  and pick the PyTorch index; macOS uses `cpu`, whose PyPI wheels include MPS.
- `override-dependencies` replaces the old `pip install --no-deps` and uninstall/reinstall steps:
  TensorFlow, TFLite, CoreML and diffq are removed, and the CPU `onnxruntime` is kept off
  Windows/Linux so it can't shadow `onnxruntime-gpu`.
- The environment is installed with `--no-install-project` and keyed by the hash of
  `pyproject.toml` + `uv.lock`. The source runs from `PYTHONPATH`, so an update that only changes
  Python code reuses the multi-GB environment.
- The source is embedded in the exe (`crates/vopre-env/build.rs`, whitelist of files) and unpacked
  per source hash. `--dev` uses `sidecar/` from the checkout instead, so edits apply on the next start.

## Process lifecycle

- Windows: created with `CREATE_NO_WINDOW`, inside a Job Object with `KILL_ON_JOB_CLOSE`.
  The app holds the only handle, so the sidecar tree (venv launcher → interpreter → ffmpeg) dies
  with the app, even after a crash.
- Every platform: the sidecar exits when its stdin closes.
- Cancel: `$/cancel` stops after the current step. Stopping at once means killing the process,
  which is safe because each finished step is cached per song.

## Decided / open

| Topic | State |
|---|---|
| Transport | Decided: JSON-RPC over stdio, local only |
| Sidecar source | Decided for now: embedded in the exe (downloadable updates later, maybe) |
| Packaging | Decided: no installer, just a program to download and run |
| UI | nsh (`vopre-app`): data folder → setup → job screen |
| Model downloads | In Rust (`vopre-env`), list from the sidecar's `models.catalog` |
| FFmpeg on macOS/Linux | Pinned 9.1 builds; Linux needs glibc ≥ 2.35. Untested on those OSes |
| Model mirrors | audio-separator's first choice, then its other URLs for the same file when that one fails |
| macOS GPU (MPS) | Used for PyTorch models, except Stem Fission. ONNX models run on the CPU unless `VOPRE_ONNX_COREML=1` |

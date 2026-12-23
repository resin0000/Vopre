# Architecture

A native app (Rust) manages one data folder and drives a headless Python **sidecar** that does
the AI work. The app owns everything the user sees (UI, text in three languages, audio preview,
setup); the sidecar only computes.

```text
┌──────────── Vopre app (Rust, one exe, no installer) ─────────────┐
│  vopre-app (gpui-kit UI)                vopre-cli (dev/test CLI)     │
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
  vopre-app/              the desktop app (gpui-kit); UI text in locales/*.yml (rust-i18n)
  vopre-nsh/              the same app on nsh, being ported screen by screen; uses vopre-app's locales
sidecar/                  Python project (pyproject.toml + uv.lock), src/vopre_sidecar/
                          (its own text: src/vopre_sidecar/locales/messages.yml)
docs/SIDECAR_PROTOCOL.md  the protocol
```

## Where the data folder is

The first run asks for a folder (default `~/.vopre`). The choice is saved in `vopre.toml` next to
the executable (beside the bundle on macOS), or in `~/.vopre/vopre.toml` when that folder isn't
writable; it is looked up in the same order. A data folder inside the executable's folder is saved
as a relative path, so a portable copy on a USB drive keeps working. App settings (language,
theme, last options) live in `<data>/settings.toml`.

## Models

The sidecar knows which files each model needs and builds the list from audio-separator's own
lookup code (`models.catalog`: URL, path, and SHA-256/size when known), plus the GAME and
beat_this checkpoints. The app downloads them (`vopre-env::download_models`: `.partial` file,
HTTP Range resume, size/SHA-256 check, cancellable). The sidecar never downloads anything;
`job.run` fails with `MODELS_MISSING` if a file is absent.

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
| Packaging | Decided: portable, no installer |
| UI | gpui-kit (`vopre-app`): data folder → setup → job screen |
| Model downloads | In Rust (`vopre-env`), list from the sidecar's `models.catalog` |
| FFmpeg on macOS/Linux | Pinned 9.1 builds; Linux needs glibc ≥ 2.35. Untested on those OSes |
| Model mirrors | One URL per file (audio-separator's first choice); no fallback mirror yet |
| macOS GPU (MPS) | Not wired in the pipeline yet (only CUDA or CPU) |

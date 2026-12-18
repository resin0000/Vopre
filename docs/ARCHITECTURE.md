# Architecture

A native app (Rust) manages one data folder and drives a headless Python **sidecar** that does
the AI work. The app owns everything the user sees (UI, text in three languages, audio preview,
setup); the sidecar only computes.

```text
┌──────────── Vopre app (Rust, one exe, no installer) ─────────────┐
│  vopre-app (gpui-kit UI, planned)       vopre-cli (proof of concept) │
│        │                                     │                        │
│        ├── vopre-env      data folder: uv, Python, FFmpeg, env, paths │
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
  vopre-env/              data folder, pinned downloads, uv, embedded sidecar source
  vopre-cli/              PoC CLI and lifecycle tests
sidecar/                  Python project (pyproject.toml + uv.lock), src/vopre_sidecar/
docs/SIDECAR_PROTOCOL.md  the protocol
assets/i18n/              UI text owned by the app (e.g. the rotating progress messages)
```

## Data folder

The user picks one folder; nothing else on the system is touched. There are no registry entries
and no PATH changes, and every cache the Python stack would put in the user profile is redirected
here (`TORCH_HOME`, `HF_HOME`, `NUMBA_CACHE_DIR`, `XDG_CACHE_HOME`, `TMP`, uv's
`UV_CACHE_DIR` / `UV_PYTHON_INSTALL_DIR`, `UV_PYTHON_INSTALL_REGISTRY=0`, …).

```text
<data>/
  tools/uv-0.13.17/          pinned, SHA-256 checked
  tools/ffmpeg-9.1/          pinned, SHA-256 checked (Windows; elsewhere from PATH for now)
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
| UI | Planned: gpui-kit (`vopre-app`) |
| Model downloads | Still in the sidecar (`models.download`); may move to `vopre-env` with a manifest |
| FFmpeg on macOS/Linux | Not pinned yet: taken from PATH |
| macOS GPU (MPS) | Not wired in the pipeline yet (only CUDA or CPU) |

![Vopre Banner](assets/banner.en.png)

**English** | [繁體中文](README.zh-TW.md)

# Vopre

A native desktop tool for **vocal stem separation and vocal MIDI transcription**. It runs completely offline on your computer, splitting songs into **instrumental, lead vocal, and harmony**, then converting vocals into MIDI and DAW project files.

**MIDI is for vocals only** (lead and harmony). The instrumental remains a single audio track: it is not split into drums, bass, or other instruments, and no instrument MIDI is generated.

> All AI separation and transcription results are **for reference only**. Review pitch, timing, and harmony by ear.

![Vopre main window](docs/screenshot.en.png)

---

## Features

- **Native desktop UI (Rust + GPUI)**: two-column layout (options panel on the left, progress and results on the right) with embedded Windows executable icon and title bar icon.
- **Three languages**: 繁體中文, English, 日本語 (switch at the top right).
- **Light & dark themes**: slightly warm grey light theme and cool slate-blue dark theme, persisted in `settings.toml`.
- **Three input modes**:
  - Local audio file (`WAV`, `FLAC`, `MP3`)
  - YouTube link (downloads audio and processes automatically)
  - Processed song (reuses cached stems and regenerates MIDI only)
- **Optional official instrumental**: when provided, aligns and subtracts the original instrumental (phase cancellation with least-squares level matching), cleans up remaining bleed with AI, and keeps the original high-quality instrumental as output.
- **AI Models Library & manual mode**:
  - Open **Models Library** from the top right to search, filter, and **click any column header to sort** (Name, Arch, Stems, Vocals SDR, Size, Status).
  - Switch between **Auto** presets and **Manual** per-step model selection (vocals/instrumental, lead/harmony, optional de-reverb for MIDI only), with save/rename/delete preset support.
  - Missing models display download sizes up front and can be cancelled or retried.
- **Vocal MIDI & quantization**:
  - Lead vocal transcription via [GAME](https://github.com/openvpi/GAME); harmony transcription via [Dettato](https://github.com/kobimusic/dettato) (notes Basic Pitch alone would miss are added back after a quality check) with beam-search multi-voice splitting.
  - Key-change tracking and timing quantization (**off by default**; `0.3` recommended when enabled).
- **DAW exports**:
  - `.dawproject`: Bitwig Studio, Studio One, Cubase 14+
  - `.rpp`: REAPER
  - `.musicxml`: MuseScore, Dorico, and other notation apps
  - Logic Pro, Ableton Live, FL Studio: drag the output stems and MIDI files directly onto `0:00` — all files share the same short lead-in silence so the first downbeat lands on a bar line.
- **Safe cancel**: stops after the current step while keeping finished stems cached.
- **GPU acceleration**: automatically uses NVIDIA CUDA when available, otherwise falls back to CPU.

---

## Output

Each processed song is saved under `outputs\<song>\`:

| File | Description |
|---|---|
| `01_Instrumental.wav`, `02_Main_Vocal.wav`, `03_Backing_Vocal.wav` | Separated audio stems |
| `04_Main_Vocal.mid` | Lead vocal MIDI (vocals only) |
| `05_Backing_Vocal.mid` | Harmony MIDI, one track per voice (`Backing_Voice_1` is highest) |
| `06_Song_Info.txt` | BPM, key, lead-in silence, and voice count summary |
| `<song>.dawproject` / `.rpp` / `07_Score_Melody.musicxml` | Exported formats you selected |

---

## Cross-platform status

- **Windows**: primary tested platform.
- **macOS**: the architecture (Rust + GPUI + Python sidecar) is cross-platform; macOS builds and testing are in progress.

---

## Development

Requires [Rust](https://rustup.rs/). Python, uv, FFmpeg, and AI models are installed into the data folder you choose (default `~\.vopre`), leaving your system clean.

```powershell
# Run the desktop app
cargo run -p vopre-app

# Run vopre-app tests
cargo test -p vopre-app

# Build release executable
cargo build --release -p vopre-app
```

CLI (`vopre-cli`):

```powershell
cargo build -p vopre-cli
.\target\debug\vopre-cli setup
.\target\debug\vopre-cli run --file song.flac --formats dawproject,rpp
.\target\debug\vopre-cli run --song "song"   # redo MIDI only
```

Python sidecar:

```powershell
cd sidecar
uv sync --extra cu128   # or --extra cpu
uv run pytest
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for architecture details.

---

## License & credits

Vopre is open source under [GPL-3.0](LICENSE). Copyright (C) 2026 resin0000. Keep this license and [NOTICE](NOTICE) when redistributing.

AI models and third-party libraries are governed by their respective licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

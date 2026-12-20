![Vopre Banner](assets/banner.en.png)

**English** | [繁體中文](README.zh-TW.md)

# Vopre

A native desktop tool for **vocal stem separation and vocal MIDI transcription**. It runs completely offline on your computer, splitting songs into **instrumental, lead vocal, and harmony**, then converting vocals into MIDI and DAW project files.

**MIDI is for vocals only** (lead and harmony). The instrumental remains a single audio track: it is not split into drums, bass, or other instruments, and no instrument MIDI is generated.

> All AI separation and transcription results are **for reference only**. Review pitch, timing, and harmony by ear.

![Vopre main window](docs/screenshot.en.png)

---

## Features

- **Native desktop UI (Rust + GPUI)**: two-column layout (source, separation, MIDI, and lyric options on the left; progress and results on the right), with embedded executable/title-bar icons and optional Windows completion/failure sound cues.
- **Three languages**: 繁體中文, English, 日本語 (switch at the top right).
- **Light & dark themes**: warm grey light theme and cool slate-blue dark theme, persisted in `settings.toml`.
- **Three input modes**:
  - Local audio file (`WAV`, `FLAC`, `MP3`)
  - YouTube link (downloads audio and processes automatically)
  - Processed song (reuses cached stems and regenerates MIDI/exports only)
- **Optional official instrumental**: when provided, aligns and subtracts the original instrumental (phase cancellation with least-squares level matching), cleans up remaining bleed with AI, and keeps the original high-quality instrumental as output.
- **AI Models Library & manual mode**:
  - Open **Models Library** from the top right to search, filter by step or installed status, and **click any column header to sort** (Name, Arch, Stems, Vocals SDR, Size, Status).
  - Switch between **Auto** tiers (**Fast / Balanced / Quality**, default **Balanced**) and **Manual** per-step model selection (vocals/instrumental, lead/harmony, optional MIDI-only de-reverb **Off / Light / Heavy**), with save/rename/delete preset support.
  - Missing models display download sizes up front and can be cancelled or retried.
- **Vocal MIDI & quantization**:
  - Lead vocal transcription via [GAME](https://github.com/openvpi/GAME) (`Small / Medium / Large`).
  - Harmony transcription via [Dettato](https://github.com/kobimusic/dettato) with Basic Pitch gap fill-in and ranked credibility filtering (`VOPRE_BACKING_ENGINE=basic_pitch` falls back to Basic Pitch only), auto 1–4 voice estimation (or manual 0–4), and beam-search multi-voice splitting.
  - Key & modulation tracking, plus timing quantization (`Smart` / `Soft` / `Off`, `1/16` / `1/32` / `1/64` grid; **off by default**, `0.3` recommended when enabled; bypassed on lead vocal while lyric alignment is active).
- **Lyrics alignment & `08_Lyrics.txt` (opt-in)**:
  - Supports **Japanese** (`RomajiASR` + `kashi-g2p` + `TiFA` + `Janome`) and **Mandarin** (`PinyinASR` + `TiFA` + `cpp-pinyin`) to align lyrics onto `04_Main_Vocal.mid`.
  - Paste optional reference lyrics for guided matching and line-by-line `08_Lyrics.txt` export, with optional line-by-line romanization (word-grouped Japanese romaji preserving non-Japanese/English words as written, or Mandarin pinyin).
- **DAW exports**:
  - `.dawproject`: Bitwig Studio, Studio One, Cubase 14+
  - `.rpp`: REAPER
  - `.musicxml`: MuseScore, Dorico, and other notation apps
  - Logic Pro, Ableton Live, FL Studio: drag the output stems and MIDI files directly onto `0:00` — all files share the same short lead-in silence so the first downbeat lands on a bar line.
- **Safe cancel**: stops after the current step while keeping finished stems cached.
- **GPU acceleration**: automatically uses NVIDIA CUDA when available, otherwise falls back to CPU.

---

## Output

Each processed song is saved under `<data>\songs\<song>\` (default `<data>` is `~\.vopre`, or a custom output folder you pick):

| File | Description |
|---|---|
| `01_Instrumental.wav`, `02_Main_Vocal.wav`, `03_Backing_Vocal.wav` | Separated audio stems |
| `04_Main_Vocal.mid` | Lead vocal MIDI (vocals only; embeds lyrics when lyric alignment is enabled) |
| `05_Backing_Vocal.mid` | Harmony MIDI, one track per voice (`Backing_Voice_1` is highest) |
| `06_Song_Info.txt` | BPM, key, modulations, lead-in silence, and voice count summary |
| `<song>.dawproject` / `.rpp` / `07_Score_Melody.musicxml` | Exported formats you selected |
| `08_Lyrics.txt` | Line-by-line lyrics with optional Romaji / Pinyin (when reference lyrics are provided) |

---

## Cross-platform status

- **Windows**: primary tested platform.
- **macOS**: the architecture (Rust + GPUI + Python sidecar) is cross-platform; macOS builds and testing are in progress.

---

## Development

Requires [Rust](https://rustup.rs/). Python, uv, FFmpeg, and AI models are installed into the data folder you choose (default `~\.vopre`, saved in `vopre.toml`), leaving your system clean.

```powershell
# Run the desktop app (or add -- --dev to load sidecar/ from this checkout)
cargo run -p vopre-app

# Run Rust workspace tests
cargo test

# Build release executable
cargo build --release -p vopre-app
```

CLI (`vopre-cli`):

```powershell
cargo build -p vopre-cli
.\target\debug\vopre-cli setup
.\target\debug\vopre-cli models --list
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

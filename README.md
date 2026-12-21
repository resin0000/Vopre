<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/banner-minimal-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="assets/banner-minimal-light.png">
  <img alt="Vopre Banner" src="assets/banner-minimal-light.png">
</picture>

**English** | [繁體中文](README.zh-TW.md)

# Vopre

A native desktop tool for **vocal stem separation and vocal MIDI transcription**. It runs completely offline on your computer, splitting songs into **instrumental, lead vocal, and backing vocals**, with optional **MMO (Inst + Backing)** export, vocal-to-MIDI transcription, lyrics alignment, and DAW project files.

**MIDI is for vocals only** (lead and backing). The instrumental remains a single audio track: it is not split into drums, bass, or other instruments, and no instrument MIDI is generated.

> All AI separation and transcription results are **for reference only**. Review pitch, timing, and harmony by ear.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshot.en.dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshot.en.light.png">
  <img alt="Vopre main window" src="docs/screenshot.en.light.png">
</picture>

---

## Features

- **Native desktop UI (Rust + GPUI)**: two-column workspace with a live **Output workflow preview** and **Compute device** controls on the right, plus top tabs for **3-Stem Separation**, **MMO (Inst + Backing)**, and **Settings**.
- **Five languages**: English, 繁體中文, 简体中文, 日本語, 한국어 (configurable in **Settings**).
- **Light & dark themes**: warm grey light theme and cool slate-blue dark theme, toggled from the top-right title bar and persisted in `settings.toml`.
- **Two main workflows**:
  - **3-Stem Separation**: splits a song into Instrumental, Main vocal, and Backing vocals, with optional vocal-to-MIDI transcription (off by default for fast stem-only runs).
  - **MMO (Inst + Backing)**: generates a ready-to-sing Music Minus One track combining the instrumental and backing vocals with the lead vocal removed.
- **Three input sources**:
  - Local audio file (`WAV`, `FLAC`, `MP3`)
  - YouTube link (downloads audio and processes automatically)
  - Processed song (reuses cached stems and regenerates MIDI/exports only)
- **Optional official instrumental**: provide a local file or YouTube link for the official instrumental to run phase-cancellation subtraction (time alignment + least-squares level matching), clean up remaining bleed with AI, and keep the original high-quality instrumental as output.
- **On-demand AI Models Library & manual mode**:
  - First-run setup downloads only the separation models for your chosen tier; MIDI, de-reverb, beat, and lyrics models download automatically when first needed.
  - Open **Models** from the top right to search, filter by step or installed status, sort by any column (Name, Arch, Stems, Vocals SDR, Size, Status), and delete models cleanly (including unpacked folders).
  - Switch between **Automatic** tiers (**Efficient / Balanced / Quality**) and **Manual** per-step model selection (vocals/instrumental, lead/backing, optional MIDI-only de-reverb **Off / Light / Heavy**), with save/rename/delete preset support.
- **BPM, Vocal MIDI & quantization**:
  - **BPM**: auto-detected (rounded to the nearest integer) or manually entered (decimals supported).
  - Lead vocal transcription via [GAME](https://github.com/openvpi/GAME) (`Small / Medium / Large`).
  - Backing vocal transcription (experimental) via [Dettato](https://github.com/kobimusic/dettato) with Basic Pitch gap fill-in and ranked credibility filtering (`VOPRE_BACKING_ENGINE=basic_pitch` falls back to Basic Pitch only), auto 1–4 voice estimation (or manual 0–4), and beam-search multi-voice splitting.
  - Key & modulation tracking, plus timing quantization (`Smart` / `Soft` / `Off`, `1/16` / `1/32` / `1/64` grid; **off by default**, `0.3` recommended when enabled; bypassed on lead vocal while lyric alignment is active).
- **Lyrics alignment & `08_Lyrics.txt` (opt-in)**:
  - Supports **Japanese** (`RomajiASR` + `kashi-g2p` + `TiFA` + `Janome`) and **Mandarin** (`PinyinASR` + `TiFA` + `cpp-pinyin`) to align lyrics onto `04_Main_Vocal.mid`.
  - Paste optional reference lyrics for guided matching and line-by-line `08_Lyrics.txt` export, with optional line-by-line romanization (word-grouped Japanese romaji preserving non-Japanese/English words as written, or Mandarin pinyin).
- **DAW & score exports (optional)**:
  - `.dawproject`: Bitwig Studio, Studio One, Cubase 14+
  - `.rpp`: REAPER
  - `.musicxml`: MuseScore, Dorico, and other notation apps
  - Logic Pro, Ableton Live, FL Studio: drag the output stems and MIDI files directly onto `0:00` — all files share the same short lead-in silence so the first downbeat lands on a bar line.
- **Hardware acceleration & load control**:
  - Automatically uses **NVIDIA CUDA** on Windows or **Apple MPS** on macOS when available, with a one-click **GPU acceleration / CPU only** toggle and a **GPU load limit** slider.
- **Safe cancel & cache management**: stops cleanly after the current step while keeping finished stems cached; clear cached stems anytime from **Settings**.

---

## Output

Each processed song is saved under `<data>\songs\<song>\` (default `<data>` is `~\.vopre`, configurable in **Settings** or overridden per run):

| File | Description |
|---|---|
| `01_Instrumental.wav`, `02_Main_Vocal.wav`, `03_Backing_Vocal.wav` | Separated audio stems (or MMO mix in MMO mode) |
| `04_Main_Vocal.mid` | Lead vocal MIDI (vocals only; embeds lyrics when lyric alignment is enabled) |
| `05_Backing_Vocal.mid` | Backing vocal MIDI, one track per voice (`Backing_Voice_1` is highest) |
| `06_Song_Info.txt` | BPM, key, modulations, lead-in silence, and voice count summary |
| `<song>.dawproject` / `.rpp` / `07_Score_Melody.musicxml` | Exported formats you selected |
| `08_Lyrics.txt` | Line-by-line lyrics with optional Romaji / Pinyin (when reference lyrics are provided) |

---

## Download & Installation

### Windows

1. Open the [**Latest Release**](https://github.com/resin0000/Vopre/releases/latest) page (or browse all versions under [GitHub Releases](https://github.com/resin0000/Vopre/releases)).
2. Scroll down to **Assets** and click **`vopre.exe`** to download.
3. Put `vopre.exe` in any folder you like and double-click it to launch.
4. On first launch, Vopre guides you through choosing a data folder (default `~\.vopre`) and automatically installs its isolated Python / uv / FFmpeg runtime and separation models there — leaving your system clean.

> If Windows SmartScreen warns about an unrecognized app, click **More info → Run anyway** (the binary is not code-signed yet).

### macOS

Cross-platform architecture (Rust + GPUI + Python sidecar with Apple MPS support); macOS packaging and testing are in progress.

---

## Development

Requires [Rust](https://rustup.rs/). Python, uv, FFmpeg, and AI models are installed into the data folder you choose (default `~\.vopre`, saved in `vopre.toml`).

```powershell
# Run the desktop app (add -- --dev to load sidecar/ from this checkout)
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

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/SIDECAR_PROTOCOL.md](docs/SIDECAR_PROTOCOL.md) for architecture and protocol details.

---

## Disclaimer

- **You are responsible for the audio you use.** Vopre is a tool for personal study, practice and cover preparation. Only process songs you own or have permission to use, and follow the copyright law where you live.
- **Outputs are derived from the original recording.** Separated stems, MMO mixes, MIDI and lyrics files still contain or reproduce the copyrighted song. Do not publish, share or sell them without the rights holders' permission.
- **YouTube links.** Downloading from YouTube is subject to YouTube's Terms of Service. Use this feature only for content you are allowed to download.
- **Not affiliated.** Vopre is not affiliated with or endorsed by YouTube, any record label, artist, or the authors of the AI models it uses.
- **No warranty.** Vopre is provided "as is", without any warranty, as stated in the [GPL-3.0](LICENSE) license. AI separation and transcription results may be inaccurate. The authors are not liable for any loss or damage, or for how you use the software or its output.

---

## License & Credits

Vopre is open source under [GPL-3.0](LICENSE). Copyright (C) 2026 resin0000. Keep this license and [NOTICE](NOTICE) when redistributing.

AI models and third-party libraries are governed by their respective licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

### Special Thanks

- **[phoxwupsh](https://github.com/phoxwupsh)** for leading the Rust rewrite: the Rust workspace, the headless Python sidecar and its JSON-RPC protocol, and the first GPUI desktop app that Vopre is built on.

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

## Why Vopre

### 🎤 One app instead of a whole toolchain

Getting the instrumental, backing-vocal stems and MIDI of a song used to look like this:

1. Save the YouTube video as audio with a downloader
2. Open a separation app and split vocals from the instrumental
3. Run separation again to split lead from backing vocals (after hunting for a suitable model)
4. Use another tool to turn the vocals into MIDI
5. Open your DAW, drag every file in, and line up the beats by hand
6. Find yet another tool if you want the lyrics aligned

**In Vopre, you paste a link and press Start.** Downloading, separation, transcription, alignment and DAW export all happen in one window, and you get one tidy folder at the end.

| | The usual way | Vopre |
|---|---|---|
| Apps needed | Downloader, separator, transcriber, DAW… | **One** |
| Steps | Export, import and rename by hand at every stage | **Paste a link → Start** |
| Choosing models | Research which model suits each step | **Pick Efficient / Balanced / Quality** |
| Beat alignment | Drag clips into place in the DAW | **Drop everything at `0:00` and it's on the grid** |
| Doing it again | Start over from scratch | **Reuse the stems, done in seconds** |

### 🙌 No technical background needed

- **Download and run**: a single `vopre.exe`. No Python to install, no commands to type, nothing to configure.
- **Guided first launch**: choose your language and a folder; everything else is set up for you.
- **No need to know AI models**: in Automatic mode just pick Efficient, Balanced or Quality and Vopre chooses the model for every step. Advanced users can switch to Manual and pick each one.
- **A workflow you can read**: before you start, the right panel lists the steps that will run and the files you'll get; while it runs you see each step's progress and the time elapsed, so you always know what it's doing.
- **Tells you when it's done**: a sound plays when processing finishes, so you can do something else in the meantime.

### 🎯 Ready to use the moment it's done

- **Clear, ordered file names**: `01_Instrumental`, `02_Main_Vocal`, `03_Backing_Vocal`, `04_Main_Vocal.mid`… you know what each file is at a glance.
- **DAW projects that just open**: export projects for REAPER, Bitwig, Studio One or Cubase with every track laid out and on the beat.
- **MMO tracks for practice**: remove the lead vocal in one click, keep the instrumental and backing vocals, adjust the backing level, and get a single file to sing along to.
- **Harmony split into parts**: backing-vocal MIDI is split into separate voices, one track each, so you can practise exactly the part you want.
- **Song info included**: BPM, key and key changes are written to a text file, handy for transcribing, arranging and practising.

### 🔁 Gets easier the more you use it

- **Come back to any song**: change MIDI settings, export another format, or make an MMO track from a song you already separated, without separating it again; just choose **Processed song** as the source.
- **Remembers how you work**: save your favourite settings as presets, and your last options are kept automatically.
- **Looks after itself**: the cache cleans itself up and updates take one click, so there's no disk space to babysit and no new versions to hunt down.

### 🌏 Made for everyone

- **Five UI languages**: English, 繁體中文, 简体中文, 日本語, 한국어, chosen on first launch.
- **Japanese and Chinese lyrics**: align lyrics to the melody automatically, with optional romaji or pinyin, which makes learning songs in another language easier.
- **Fits your computer**: uses your graphics card when there is one and falls back to the CPU when there isn't. Lower the GPU load limit and your computer stays usable while Vopre works.

---

## Features

- **Native desktop UI (Rust + GPUI)**: two-column workspace with a live **Output workflow preview** and **Compute device** controls on the right, plus top tabs for **3-Stem Separation**, **MMO (Inst + Backing)**, and **Settings**.
- **Five languages**: English, 繁體中文, 简体中文, 日本語, 한국어 (chosen on first launch, changeable in **Settings**).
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
- **Safe cancel & cache management**: stops cleanly after the current step while keeping finished stems cached. When the cache grows past its limit (200 MB by default, adjustable or off in **Settings**), the songs used longest ago are cleaned up automatically; you can also clear it anytime.
- **One-click updates**: when a new version is out, press **Update and restart** in **Settings** to download, verify and relaunch.

---

## Under the Hood

<details>
<summary>See what Vopre takes care of behind the scenes</summary>

### 🎯 Built for covers and vocal practice
- **One song, three uses**: a single separation gives you an MMO track for practice, stems and MIDI for working out harmonies, and a DAW project that opens ready to go.
- **Vocals first**: MIDI is made for the lead and backing vocals only, and backing vocals can be split into separate voices, one track each.
- **Aligned on arrival**: every stem and MIDI file shares one timeline with the same lead-in, so the first downbeat lands on a bar line; drop them into any DAW at `0:00` and they're on the grid.
- **Official instrumental assist**: when you have the official instrumental, Vopre isolates the vocals by phase cancellation, lets AI clean up what's left, and keeps the original instrumental at full quality.

### 🔒 Offline, clean, and out of your way
- **Runs entirely on your computer**: your audio is never uploaded. Once models are downloaded, separation and transcription work offline (YouTube links aside).
- **One folder, nothing scattered**: the Python runtime, AI models, cache and settings all live in the folder you choose. Nothing is written to the registry and your own Python installs are untouched. Delete the folder and Vopre is gone.
- **Portable**: the folder can be recorded as a relative path, so the app and its folder can move together to another drive or a USB stick.
- **A single executable**: just `vopre.exe`, no installer. The first launch walks you through language and folder; the rest installs itself.

### ⚡ Saves time and disk space
- **Models on demand**: first-run setup downloads only the separation models; MIDI, lyrics and de-reverb models arrive the first time you use them.
- **No need to redo a song**: stem caches are identified by source, not by title, so changing the output folder or redoing only the MIDI reuses the existing stems. Different songs with the same title are numbered automatically and never overwrite each other.
- **Lossless, compact cache**: cached stems are stored as 24-bit FLAC, about half the size of WAV with no loss in quality.
- **Automatic cleanup**: when the song cache grows past its limit (200 MB by default), the songs used longest ago are removed; Python environments from older versions are removed after an update.
- **Updates without reinstalling**: code and dependencies are tracked separately, so most updates are ready in seconds; the Python environment is rebuilt only when its packages actually change.

### 🛡️ Dependable
- **Downloads survive interruptions**: every download goes to a temporary file, resumes where it left off, and is checked for size and SHA-256 before it's used.
- **No half-written files**: settings, engine files and updates are written in full first and swapped in at once, so a crash or power cut never leaves a broken file behind.
- **Safe one-click updates**: press "Update and restart" in Settings; the download is verified before it replaces the app, and the original is put back if the swap fails.
- **Safe cancel**: cancel any time; Vopre stops after the current step and keeps the stems it has finished.
- **No conflicts**: models in use can't be deleted while a song is processing, and processing doesn't start while models are downloading.

### 🌏 Thoughtful localisation
- **Five UI languages**: English, 繁體中文, 简体中文, 日本語, 한국어, with automated tests making sure every text is translated in every language.
- **The right glyphs**: the UI font follows the UI language (for example Yu Gothic UI for Japanese), so Windows doesn't draw Japanese kanji with Chinese glyph shapes.
- **Lyrics in Japanese and Chinese**: lyrics can be aligned into the MIDI, with optional romaji or pinyin.

### 🧩 Architecture
- **Native UI × Python AI engine**: the interface is written in Rust with GPUI, so it starts fast and stays light; AI work runs in a separate Python engine (the sidecar), and the two talk over a versioned JSON-RPC protocol.
- **Engine built in**: the Python engine's code is embedded in the executable, and [uv](https://github.com/astral-sh/uv) installs exactly the locked package versions, so every computer gets the same environment.
- **Hardware acceleration**: NVIDIA CUDA on Windows and Apple MPS on macOS, with an adjustable GPU load limit so your computer stays usable.
- **No leftover processes**: when the app closes, the Python engine and everything it started close with it; nothing keeps using your GPU in the background.

</details>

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

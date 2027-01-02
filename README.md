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

**In Vopre, you paste a link and press Separate.** Downloading, separation, transcription, alignment and DAW export all happen in one window, and you get one tidy folder at the end.

| | The usual way | Vopre |
|---|---|---|
| Apps needed | Downloader, separator, transcriber, DAW… | **One** |
| Steps | Export, import and rename by hand at every stage | **Paste a link → Separate** |
| Choosing models | Research which model suits each step | **Pick Efficient / Balanced / Quality** |
| Beat alignment | Drag clips into place in the DAW | **Drop everything at `0:00` and it's on the grid** |
| Doing it again | Start over from scratch | **Reuse the stems, done in seconds** |

### 🙌 No technical background needed

- **Download and run**: a single `vopre.exe`. No Python to install, no commands to type, nothing to configure.
- **Guided first launch**: choose your language and a folder; everything else is set up for you.
- **No need to know AI models**: just pick Efficient, Balanced or Quality and Vopre chooses the model for every step. Advanced users can choose each one themselves.
- **A workflow you can read**: before you start, the bar at the bottom says what you'll get and what has to be downloaded first; while it runs it shows each step's progress and the time elapsed, so you always know what it's doing.
- **Tells you when it's done**: a sound plays when processing finishes, so you can do something else in the meantime.

### 🎯 Ready to use the moment it's done

- **Clear, ordered file names**: `01_Instrumental`, `02_Main_Vocal`, `03_Backing_Vocal`, `04_Main_Vocal.mid`… you know what each file is at a glance.
- **DAW projects that just open**: export projects for REAPER, Bitwig, Studio One or Cubase with every track laid out and on the beat.
- **MMO tracks for practice**: remove the lead vocal in one click, keep the instrumental and backing vocals, adjust the backing level, and get a single file to sing along to.
- **Harmony split into parts**: backing-vocal MIDI is split into separate voices, one track each, so you can practise exactly the part you want.
- **Song info included**: BPM, key and key changes are written to a text file, handy for transcribing, arranging and practising.

### 🔁 Gets easier the more you use it

- **Come back to any song**: listen to its tracks, change MIDI settings, export another format, or make an MMO track from a song you already separated, without separating it again; just open it under **Songs**.
- **Remembers how you work**: save your favourite settings as presets, and your last options are kept automatically.
- **Looks after itself**: the cache cleans itself up and updates take one click, so there's no disk space to babysit and no new versions to hunt down.

### 🌏 Made for everyone

- **Five UI languages**: English, 繁體中文, 简体中文, 日本語, 한국어, chosen on first launch.
- **Japanese and Chinese lyrics**: align lyrics to the melody automatically, with optional romaji or pinyin, which makes learning songs in another language easier.
- **Fits your computer**: uses your graphics card when there is one and falls back to the CPU when there isn't. Lower the GPU load limit and your computer stays usable while Vopre works.

---

## Features

- **Native desktop UI (Rust + nsh)**: a sidebar with **Separate stems**, **Backing track (MMO)**, **Songs**, **Models** and **Settings**, and a bar at the bottom of every page to start a job, follow it and open the result.
- **Five languages**: English, 繁體中文, 简体中文, 日本語, 한국어 (chosen on first launch, changeable in **Settings**).
- **Light & dark themes**: choose one in **Settings**, or let Vopre follow the system.
- **Two main workflows**:
  - **Separate stems**: splits a song into Instrumental, Main vocal, and Backing vocals, with optional vocal-to-MIDI transcription (off by default for fast stem-only runs).
  - **Backing track (MMO)**: generates a ready-to-sing Music Minus One track combining the instrumental and backing vocals with the lead vocal removed.
- **Two input sources**:
  - Local audio file (`WAV`, `FLAC`, `MP3`)
  - YouTube link (downloads audio and processes automatically)
- **Songs you already made**: open one under **Songs** to play its tracks, redo only its MIDI, lyrics and exports from the cached stems, or make a backing track from it.
- **Duet separation (optional, off by default)**: splits the vocals into two singers (**male / female** or **any two**), each into lead and harmony, as four extra stems (`09`–`12`), plus matching per-singer lead & harmony MIDI files when MIDI is enabled. The model is downloaded only if you turn it on; on the Quality tier it added about 3–4 minutes per song for the stems alone and 6.5–8 minutes with MIDI (2 songs of 5–6 minutes measured on an RTX 4070 Ti). Not for songs with one singer: the models spread that singer (or overdubbed harmonies) over both stems.
  - ⚠️ Neither duet model's author **states a license, which does not mean it is free to use**. Get the author's permission before commercial use; businesses and public services should avoid models whose license forbids it or is not stated.
- **Optional official instrumental**: provide a local file or YouTube link for the official instrumental to run phase-cancellation subtraction (time alignment + least-squares level matching), clean up remaining bleed with AI, and keep the original high-quality instrumental as output.
- **On-demand AI Models Library & manual mode**:
  - First-run setup downloads only the separation models for your chosen tier; MIDI, de-reverb, beat, and lyrics models download automatically when first needed.
  - Open **Models** in the sidebar to search, filter by step or installed status, sort (by name, arch, stems, vocals SDR, size or status), and delete models cleanly (including unpacked folders).
  - Pick a quality (**Efficient / Balanced / Quality**), or turn on **Choose models yourself** and select one for each step (vocals/instrumental, lead/backing, optional MIDI-only de-reverb **Off / Light / Heavy**), with save/rename/delete preset support.
- **BPM, Vocal MIDI & quantization**:
  - **BPM**: auto-detected (rounded to the nearest integer) or manually entered (decimals supported). If it came out at half or double the real tempo, redo the song at **×2** or **÷2**; Vopre remembers the corrected tempo for that song.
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
  - Automatically uses **NVIDIA CUDA** on Windows or **Apple MPS** on macOS when available. **Settings** has the choice between **GPU** and **CPU** and a **GPU load limit** slider.
- **Safe cancel & cache management**: stops cleanly after the current step while keeping finished stems cached. When the cache grows past its limit (200 MB by default, adjustable or off in **Settings**), the songs used longest ago are cleaned up automatically; you can also clear it anytime.
- **One-click updates**: when a new version is out, press **Update and restart** in **Settings** to download, verify and relaunch.

---

## Under the Hood

The interface is simple on purpose; behind it is a fair amount of design aimed at being reliable, frugal and clean:

### 🧩 Architecture: native UI × Python AI engine
- **The right language for each job**: the interface is written in **Rust + [nsh](https://github.com/longbridge/nsh)**, so it runs natively, starts fast and stays light. AI work stays in the Python ecosystem (PyTorch, audio-separator and friends) and runs in a separate **sidecar** process.
- **A versioned protocol**: the two talk **JSON-RPC** over stdio. The protocol carries a version number and defines progress, cancellation and errors (see [docs/SIDECAR_PROTOCOL.md](docs/SIDECAR_PROTOCOL.md)).
- **No leftover processes**: on Windows the sidecar runs inside a **Job Object**, so when the app exits the system closes the engine and everything it started. No zombie process keeps using the GPU.
- **Mutually exclusive work**: processing and the model library share one activity state. Models can't be deleted or downloaded while a song is processing, and processing can't start while models are downloading.

### 📦 Embedded engine with two fingerprints
- **The engine ships inside the executable**: the sidecar's Python source is embedded in `vopre.exe` at build time and unpacked into the data folder on first run; there is no separate code download.
- **Code and dependencies are fingerprinted separately**:
  - `SOURCE_HASH` covers only the code and decides which sidecar copy to unpack;
  - `DEPS_HASH` covers only `pyproject.toml` and `uv.lock` and names the Python environment.

  So an update that only changes code is **ready in seconds**; the multi-GB PyTorch environment is rebuilt only when dependencies actually change.
- **Reproducible environments**: [uv](https://github.com/astral-sh/uv) installs from `uv.lock` (`--frozen`), so every computer gets exactly the same package versions. The release script refuses to publish when `uv.lock` and `pyproject.toml` are out of sync, so users never rebuild their environment for nothing.

### 🔒 One folder, nothing leaks out
- **Everything in one place**: through `UV_CACHE_DIR`, `UV_PYTHON_INSTALL_DIR`, `UV_NO_CONFIG` and friends, the Python runtime, package cache, virtual environments, models and song cache all live in the folder the user chooses. Nothing is written to the Windows registry (PEP 514), and the user's own uv/Python configuration has no effect.
- **One config file**: the settings and the folder's location are in a single `vopre.toml` in the system's place for app settings (`%APPDATA%\Vopre` on Windows). If there is a `vopre.toml` next to the executable, that one is used instead.
- **Hard links save space**: uv builds environments by hard-linking from its cache, so several environments share the same files instead of duplicating them.

### 🎵 Song cache identity
- **By source, not by title**: each song is identified by a source ID. Different songs with the same title become "Title_2", "Title_3"… and never overwrite each other.
- **Cache separate from output**: the cache always lives in `cache/songs/` inside the data folder and is shared wherever you export, so changing the output folder, redoing only the MIDI or making an MMO track all reuse it.
- **A marker in every output folder**: a tiny `.vopre.json` stays in each output folder. Even after the cache is cleared, Vopre knows the stems there are finished files that already have their lead-in, so redoing the MIDI never pads them twice, and folders Vopre didn't create are never overwritten. It also holds the tempo you corrected with ×2 or ÷2, which survives clearing the cache and is forgotten when you delete the song.
- **Lossless and compact**: cached stems are 24-bit FLAC, about half the size of WAV; caches in older layouts are moved to the new location when they are next used.

### ⏱️ One timeline for every output
- **Raw and finished stems kept apart**: the cache keeps the unpadded raw stems to recompute from; the stems, MIDI and DAW projects you receive all get the same lead-in, so the first downbeat lands on a bar line.
- **Consistent across DAWs**: everything shares one timeline, whether you open the exported `.dawproject`/`.rpp` or drag the files into Logic, Ableton or FL Studio; line them up at `0:00` and they're on the grid.

### 🛡️ Nothing half-written ever looks finished
- **Downloads**: written to `.partial` first, resumed with HTTP Range requests, and renamed into place only after the size and SHA-256 match. Cancelling deletes the partial file; a network error keeps it for resuming.
- **Settings**: written to a temporary file and swapped in with an atomic rename.
- **Sidecar source**: unpacked into a scratch folder, marked `.complete`, then renamed into place as a whole.
- **One-click updates**: Windows can't overwrite a running executable but can rename it. The new version is downloaded to `vopre.update.exe` and checked against its SHA-256; the running app is renamed to `vopre.old.exe`, the new one takes its place, and the app restarts. If the second step fails the original is put back. Leftovers are removed in the background on the next start.

### 🧹 A folder that tidies itself
- **Least-recently-used cache cleanup**: the sidecar touches a song's `.last_used` marker whenever a job uses it. When the cache is over its limit, the songs used longest ago go first, and the most recent song is always kept so a song you just processed is never deleted right away.
- **Old environments recycled**: after an update, Python environments and sidecar copies from older versions are renamed to `.trash-*` and deleted on a background thread, so startup isn't held up. On Windows a folder still used by another running version can't be renamed, so it is skipped and retried next time.
- **Interrupted runs cleaned up**: temporary files left by an interrupted run are cleared on startup.

### 🌏 Localisation details
- **Fonts follow the UI language**: Windows picks the UI font from the system language, which draws Japanese kanji with Chinese glyph shapes (and vice versa). Vopre switches to Microsoft JhengHei UI, Microsoft YaHei UI, Yu Gothic UI or Malgun Gothic to match the UI language, so every language shows the right glyphs.
- **Automated translation checks**: tests make sure every text the code uses exists in all five languages, that placeholders match, and that every text with placeholders is given its values.
- **Progress messages that don't repeat**: each processing stage has 50 progress lines, so a long wait doesn't show the same sentence over and over.

### 🌐 Restrained networking
- **Online only when needed**: models download on demand; yt-dlp checks for updates at most once a day and, after a failure, waits an hour before trying again, so an offline machine doesn't wait for a timeout on every start.
- **Unobtrusive update checks**: checking for a new version happens in the background and fails silently without getting in the way.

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
| `09_Male_Lead.wav` – `12_Female_Harmony.wav` (+ `.mid`) | Duet separation (optional): lead and harmony stems (and MIDI when MIDI is enabled) of each singer; named `Singer1` / `Singer2` for "any two". Audio stems are muted tracks in DAW projects |

---

## Download & Installation

### Windows

1. Open the [**Latest Release**](https://github.com/resin0000/Vopre/releases/latest) page (or browse all versions under [GitHub Releases](https://github.com/resin0000/Vopre/releases)).
2. Scroll down to **Assets** and click **`vopre.exe`** to download.
3. Put `vopre.exe` in any folder you like and double-click it to launch.
4. On first launch, Vopre guides you through choosing a data folder (default `~\.vopre`) and automatically installs its isolated Python / uv / FFmpeg runtime and separation models there — leaving your system clean.

> If Windows SmartScreen warns about an unrecognized app, click **More info → Run anyway** (the binary is not code-signed yet).

### macOS

Cross-platform architecture (Rust + nsh + Python sidecar with Apple MPS support); macOS packaging and testing are in progress.

---

## Development

Requires [Rust](https://rustup.rs/), and on Linux the GTK 4 development packages (4.14 or later). Python, uv, FFmpeg, and AI models are installed into the data folder you choose (default `~\.vopre`, saved in `%APPDATA%\Vopre\vopre.toml` on Windows).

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

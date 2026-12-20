![Vopre Banner](assets/banner.en.png)

**English** | [繁體中文](README.zh-TW.md)

# Vopre

A desktop tool for cover songs. It splits a song into **instrumental, lead vocal and harmony** on your own computer, turns the **vocals** into MIDI, and exports DAW project files (`.dawproject`, `.rpp`, `.musicxml`).

**MIDI is for vocals only** (lead and harmony). The instrumental stays as one audio track: it is not split into drums, bass or other instruments, and no instrument MIDI is made.

> All separation and transcription results are **for reference only**. Check pitch, timing and harmony by ear.

![Vopre main window](docs/screenshot.en.png)

---

## Features

- **Interface in three languages**: 繁體中文, English, 日本語. Switch at the top right.
- **Models on demand**: options marked “Download” show their size and install after you confirm. You can cancel or retry.
- **Desktop window**: opens like any other app, no browser or terminal needed.
- **Two ways to work**: a new song (YouTube link or local WAV / FLAC / MP3), or a processed song (redo the MIDI only).
- **Preview the stems**: play instrumental, lead or harmony, one at a time, then download a `.zip`.
- **Safe cancel**: processing stops after the current step, and finished stems stay cached.
- **Light and dark themes**.
- **Uses your GPU when you have one** (NVIDIA), otherwise the CPU. GPU use is limited to 80% and CPU use to 60%.
- **Key changes and smart quantization**: the key is tracked in 4-second blocks, so notes snap to the key of each section, and timing is quantized musically rather than to a fixed grid.
- **In the engine, not yet in the app**: a Balanced preset, optional Chinese / Japanese lyric alignment, and DirectML (AMD / Intel) acceleration.

---

## Getting started (Windows)

**The AI models run on your own computer.** Your songs are never uploaded and there is no usage limit, but the setup is large and can take over an hour on a slow connection.

| Version | Disk space | Free space needed | A 3-minute song takes |
|---|---|---|---|
| Graphics card (NVIDIA, recent driver) | about 8 GB | 14 GB | about 50 seconds |
| CPU (any PC) | about 3 GB | 5 GB | about 6 minutes |

Measured on an RTX 4070 Ti PC with the Fast models (High quality takes over twice as long); other computers will differ. RTX 50 series cards are untested.

> **The app is being rewritten** on this branch: a native Rust UI (gpui) that manages its own data folder and runs the AI engine as a Python sidecar. Nothing is installed on the system; everything lives in a folder you choose. The old setup wizard and NiceGUI window are gone here; the new app (`vopre-app`) works but is still early. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

### Development

You need [Rust](https://rustup.rs/). Python, uv, FFmpeg and the models are downloaded into the data folder.

```powershell
cargo run -p vopre-app                      # the app; the first run asks for the data folder (default ~\.vopre)
```

The same steps from the command line (the data folder defaults to the one the app saved, else `~\.vopre`):

```powershell
cargo build -p vopre-cli
$env:VOPRE_DATA_DIR = "D:\VopreData"        # optional; any folder, can be on another drive
.\target\debug\vopre-cli setup              # uv, FFmpeg, Python environment (GPU or CPU build picked automatically)
.\target\debug\vopre-cli models --sep fast --game small
.\target\debug\vopre-cli run --file song.flac --formats dawproject,rpp
.\target\debug\vopre-cli run --song "song"  # redo the MIDI only
```

`vopre-cli run` downloads any missing models first. Add `--dev` (app: `--dev` in debug builds, or `VOPRE_DEV_SIDECAR=1`) to run the Python code from `sidecar/` in this checkout instead of the copy built into the binary, and `-v` to see the engine's log (always written to `<data>\logs\sidecar.log`). Ctrl+C cancels after the current step; press it again to stop at once.

Python side: `cd sidecar; uv sync --extra cu128` (or `--extra cpu`), then `uv run pytest`.

### macOS

The architecture (Rust + GPUI + Python sidecar) is cross-platform and supports macOS; macOS builds and testing are in progress.

---

## Which separation quality?

| | Fast | High quality |
|---|---|---|
| A 3-minute song (GPU) | about 1 minute | about 2.5 minutes |
| Model size | about 120 MB | about 800 MB (downloaded when first chosen) |
| Instrumental | Good | About the same |
| Lead vocal | Sometimes picks up harmony or noise | Cleaner |
| Harmony | Often quiet or missing parts | Clearly more complete |
| Best for | Instrumentals, quick previews | Picking out harmonies, arranging with MIDI |

Times measured on an RTX 4070 Ti. The sound comparison is from one song; other songs will differ. High quality has not been timed on the CPU version and is much slower there.

---

## Output

Each song is saved in `outputs\<song name>\`:

| File | Content |
|---|---|
| `01_Instrumental.wav`, `02_Main_Vocal.wav`, `03_Backing_Vocal.wav` | Stems |
| `04_Main_Vocal.mid` | Lead vocal MIDI (vocals only, no instruments) |
| `05_Backing_Vocal.mid` | Harmony MIDI, one track per part (`Backing_Voice_1` is the highest) |
| `06_Song_Info.txt` | BPM, key and other details |
| `<song>.dawproject` / `.rpp` / `07_Score_Melody.musicxml` | The export formats you ticked (`.dawproject`: Bitwig, Studio One, Cubase 14+; for Logic, Ableton, FL Studio drag the stems and MIDI in at 0:00) |
| `<song>_CoverPack.zip` | Everything above except the `.dawproject` (it already contains the stems) |

All WAV and MIDI files start with the same short silence (less than one bar), so the first downbeat lands on a bar line. Place every file at 0:00 in your DAW.

---

## Models

| Purpose | Fast | High quality |
|---|---|---|
| Vocals / instrumental | `Kim_Vocal_2.onnx` (~67 MB) | `model_bs_roformer_ep_317_sdr_12.9755.ckpt` (~610 MB) |
| Lead / harmony | `UVR_MDXNET_KARA_2.onnx` (~53 MB) | `bs_roformer_karaoke_anvuew.ckpt` (~204 MB) |
| De-reverb (optional, lead vocal MIDI only) | `UVR-DeEcho-DeReverb.pth` (~213 MB) | `dereverb_mel_band_roformer_anvuew_sdr_19.1729.ckpt` (~871 MB) |
| Beat detection | `beat_this-final0.ckpt` (~77 MB) | same |

The engine also has a **Balanced** preset (`UVR-MDX-NET-Voc_FT.onnx` + `UVR_MDXNET_KARA_2.onnx`, all ONNX); in the app, pick those two models under Custom.

Lead vocal transcription uses [GAME](https://github.com/openvpi/GAME) in three sizes: Fast (~44 MB), Standard (~171 MB) and Precise (~345 MB). Harmony transcription uses Basic Pitch. Models are stored in `models\`.

---

## Licence and credits

Vopre is open source under [GPL-3.0](LICENSE). Copyright (C) 2026 resin0000. If you share it or a modified version, you must keep it open source under the same licence, keep the [NOTICE](NOTICE), and credit resin0000 with a link to this repository.

The AI models and libraries keep their own terms, listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Note that the GAME model weights are non-commercial (CC BY-NC-SA 4.0), and several separation models state no licence. Thanks to Ultimate Vocal Remover and its developers, and to all model authors.

## Terms of use and disclaimer

1. **Your responsibility**: use it only with songs you have the right to use. Downloading from YouTube must follow YouTube's terms. Unauthorised release of other people's music is infringement.
2. **Accuracy**: AI results are for reference and are not guaranteed to be correct.
3. **Copyright**: this tool only processes audio on your computer. It provides and stores no copyrighted music. Make sure your sources are lawful; you are responsible for any dispute or loss arising from your use.
4. **As is**: the software comes without any warranty. Third-party components (FFmpeg, PyTorch and others) belong to their authors under their own licences.

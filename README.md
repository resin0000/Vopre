![Vopre Banner](assets/banner.en.png)

**English** | [繁體中文](README.zh-TW.md)

# Vopre

A desktop tool for cover songs. It splits a song into **instrumental, lead vocal and harmony** on your own computer, turns the **vocals** into MIDI, and exports DAW and vocal-synth project files (`.dawproject`, `.rpp`, `.musicxml`, `.ustx`, `.svp`, `.vsqx`).

**MIDI is for vocals only** (lead and harmony). The instrumental stays as one audio track: it is not split into drums, bass or other instruments, and no instrument MIDI is made.

> All separation and transcription results are **for reference only**. Check pitch, timing and harmony by ear.

![Vopre main window](docs/screenshot.en.png)

---

## Features

- **Interface in three languages**: 繁體中文, English, 日本語. Switch at the top right.
- **Models on demand**: options marked “Download” show their size and install after you confirm. You can cancel or retry.
- **Desktop window**: opens like any other app, no browser or terminal needed.
- **Two ways to work**: a new song (YouTube link or local WAV / FLAC / MP3), or a processed song (redo the MIDI only).
- **Three quality presets**: Fast, Balanced, and Best quality directly pair vocal separation with matching GAME lead-transcription model size (Small / Medium / Large).
- **Preview the stems**: play instrumental, lead or harmony, then download a `.zip`.
- **Safe cancel**: processing stops after the current step, and finished stems stay cached.
- **Light and dark themes**.
- **Uses your GPU when you have one** (NVIDIA CUDA, or AMD / Intel Arc via Windows DirectML for ONNX models), otherwise the CPU. GPU use is limited to 80% and CPU use to 60%.
- **Musical smart quantization & optional ZH/JA lyric alignment**: global DP beat-ladder snapping, OpenUtau `.ustx` / Synthesizer V `.svp` / Vocaloid `.vsqx` export with 10 ms F0 pitch curves, and opt-in lightweight ONNX lyric alignment with legato splitting.

---

## Getting started (Windows)

**The AI models run on your own computer.** Your songs are never uploaded and there is no usage limit, but the setup is large and can take over an hour on a slow connection.

| Version | Disk space | Free space needed | A 3-minute song takes |
|---|---|---|---|
| **Full NVIDIA GPU [A]** (supports BS-RoFormer Best Quality; largest & slowest, NVIDIA-only) | ~8 GB | 14 GB | ~1–2.5 minutes |
| **Balanced DirectML GPU [C]** (no large CUDA runtime; accelerates Balanced / Fast ONNX on NVIDIA, AMD & Intel) | ~3.5 GB | 6 GB | ~1 minute |
| **Light CPU [B]** (works on any PC without a GPU; best with Fast models) | ~3 GB | 5 GB | 6+ minutes |

Measured on an RTX 4070 Ti PC with the Fast models (High quality takes over twice as long); other computers will differ. RTX 50 series cards are untested.

### From the source folder

Double-click **`scripts\安裝Vopre.bat`** (the script messages are in Chinese). It installs Python 3.11 and FFmpeg through `winget`, creates `venv\`, and lets you pick your compute backend and models to download. Then open **Vopre** from the desktop shortcut or `scripts\啟動Vopre.bat`.

<details>
<summary>Manual installation</summary>

You need [Python 3.11 (64-bit)](https://www.python.org/downloads/release/python-3119/) and [FFmpeg](https://www.gyan.dev/ffmpeg/builds/) (on `PATH`, or in `Vopre\ffmpeg\`).

```powershell
python -m venv venv
.\venv\Scripts\Activate.ps1
python -m pip install --upgrade pip

# [A] Full NVIDIA GPU (supports BS-RoFormer Best quality)
pip install torch==2.7.1 torchaudio==2.7.1 torchvision==0.22.1 --index-url https://download.pytorch.org/whl/cu128
pip install onnxruntime-gpu==1.24.4

# [C] Balanced DirectML GPU (NVIDIA / AMD / Intel ONNX acceleration, no CUDA runtime)
# pip install torch==2.7.1 torchaudio==2.7.1 torchvision==0.22.1 --index-url https://download.pytorch.org/whl/cpu
# pip install onnxruntime-directml

# [B] CPU only (much slower)
# pip install torch==2.7.1 torchaudio==2.7.1 torchvision==0.22.1 --index-url https://download.pytorch.org/whl/cpu
# pip install onnxruntime

pip install -r requirements.txt
pip install --no-deps audio-separator==0.49.1 basic-pitch==0.4.0

# With an NVIDIA GPU [A]: swift-f0 pulls in the CPU build of onnxruntime, so put the GPU build back
pip uninstall -y onnxruntime
pip install --force-reinstall --no-deps onnxruntime-gpu==1.24.4

python src\launcher.py
```

</details>

### macOS

A macOS version is **planned**. It is not available yet.

---

## Which quality preset?

| | Fast | Balanced | Best quality |
|---|---|---|---|
| Model size | ~165 MB | ~290 MB | ~1.1 GB |
| GPU acceleration | All GPUs (ONNX) | All GPUs (ONNX) | Separation: NVIDIA CUDA only (ONNX steps on any GPU) |
| Lead vocal & MIDI | Good for quick previews | Clean pure-ONNX vocals + Medium GAME | Cleanest separation + Large GAME |
| Harmony | Sometimes quiet or missing parts | Balanced | Clearly more complete |
| Best for | Instrumentals, quick previews, CPU | Everyday cover use without CUDA | Picking out harmonies, highest MIDI accuracy |

Measured on an RTX 4070 Ti: Fast takes ~1 minute for a 3-minute song, Best quality takes over twice as long. CPU-only execution is much slower.

---

## Output

Each song is saved in `outputs\<song name>\`:

| File | Content |
|---|---|
| `01_Instrumental.wav`, `02_Main_Vocal.wav`, `03_Backing_Vocal.wav` | Stems |
| `04_Main_Vocal.mid` | Lead vocal MIDI (vocals only, no instruments) |
| `05_Backing_Vocal.mid` | Harmony MIDI, one track per part (`Backing_Voice_1` is the highest) |
| `06_Song_Info.txt` | BPM, key and other details |
| `<song>.dawproject` / `.rpp` / `.ustx` / `.svp` / `.vsqx` / `07_Score_Melody.musicxml` | The export formats you ticked (`.ustx` / `.svp` include F0 pitch curves and harmony tracks) |
| `<song>_CoverPack.zip` | Everything above |

All WAV and MIDI files start with the same short silence (less than one bar), so the first downbeat lands on a bar line. Place every file at 0:00 in your DAW.

---

## Models

| Purpose | Fast | Balanced | Best quality |
|---|---|---|---|
| Vocals / instrumental | `Kim_Vocal_2.onnx` (~67 MB) | `UVR-MDX-NET-Voc_FT.onnx` (~67 MB) | `model_bs_roformer_ep_317_sdr_12.9755.ckpt` (~610 MB) |
| Lead / harmony | `UVR_MDXNET_KARA_2.onnx` (~53 MB) | `UVR_MDXNET_KARA_2.onnx` (~53 MB) | `bs_roformer_karaoke_anvuew.ckpt` (~204 MB) |
| Lead vocal MIDI ([GAME](https://github.com/openvpi/GAME)) | `GAME Small` (~44 MB) | `GAME Medium` (~171 MB) | `GAME Large` (~345 MB) |
| De-reverb (for lead vocal MIDI only) | `UVR-DeEcho-DeReverb.pth` (~213 MB) / `Reverb_HQ_By_FoxJoy.onnx` (~67 MB on DirectML) | same | same |
| Beat detection | `beat_this-final0.ckpt` (~77 MB) | same | same |

Harmony transcription uses Basic Pitch. Optional ZH/JA lyric alignment downloads `TIFA` (~144 MB) plus `PinyinASR` (~168 MB, ZH) or `RomajiASR` + `kashi-g2p` (~303 MB, JA). Models are stored in `models\`.

---

## Licence and credits

Vopre is open source under [GPL-3.0](LICENSE). Copyright (C) 2026 resin0000. If you share it or a modified version, you must keep it open source under the same licence, keep the [NOTICE](NOTICE), and credit resin0000 with a link to this repository.

The AI models and libraries keep their own terms, listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Note that the GAME model weights are non-commercial (CC BY-NC-SA 4.0), and several separation models state no licence. Thanks to Ultimate Vocal Remover and its developers, and to all model authors.

## Terms of use and disclaimer

1. **Your responsibility**: use it only with songs you have the right to use. Downloading from YouTube must follow YouTube's terms. Unauthorised release of other people's music is infringement.
2. **Accuracy**: AI results are for reference and are not guaranteed to be correct.
3. **Copyright**: this tool only processes audio on your computer. It provides and stores no copyrighted music. Make sure your sources are lawful; you are responsible for any dispute or loss arising from your use.
4. **As is**: the software comes without any warranty. Third-party components (FFmpeg, PyTorch and others) belong to their authors under their own licences.

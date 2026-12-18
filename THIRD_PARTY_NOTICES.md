# 第三方元件與模型 / Third-party components and models

EasyCover 本身以 GPL-3.0 授權；下列元件與模型**各自依其作者的條款**，不因此改變。
EasyCover's own code is GPL-3.0. The components and models below **keep their own authors' terms**.

本儲存庫與安裝檔不包含任何模型；模型在安裝或使用時從原發布位置下載。
Neither the repository nor the installer contains any model; models are downloaded from their publishers.

查詢日期 / Checked: 2026-12-17。「未聲明」表示查詢時沒有找到作者明示的授權，不代表可以自由使用。
"Not stated" means no explicit licence from the author was found. It does not mean free to use.

## 模型 / Models

| Model | Purpose | Authors | Licence of the weights |
|---|---|---|---|
| `model_bs_roformer_ep_317_sdr_12.9755.ckpt` (BS-RoFormer) | Vocals / instrumental | viperx | Not stated |
| `mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt` | Lead / harmony | aufr33, viperx | Not stated |
| `Kim_Vocal_2.onnx` | Vocals / instrumental (fast) | Kimberley Jensen, via UVR | Not stated |
| `UVR_MDXNET_KARA_2.onnx` | Lead / harmony (fast) | UVR community | Not stated |
| `UVR-DeEcho-DeReverb.pth` | De-reverb (fast) | FoxJoy, via UVR | Not stated |
| `dereverb_mel_band_roformer_anvuew_sdr_19.1729.ckpt` | De-reverb (high quality) | anvuew | Not checked yet |
| [beat_this](https://github.com/CPJKU/beat_this) `final0` | Beat detection | CPJKU | MIT |
| [GAME](https://github.com/openvpi/GAME) 1.0.3 | Lead vocal transcription | openvpi | [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/) ([author's statement](https://github.com/openvpi/GAME/issues/6)): non-commercial, share-alike for the weights; the author states it does not restrict the data processed with them |
| [Basic Pitch](https://github.com/spotify/basic-pitch) | Harmony transcription | Spotify | Apache-2.0 |

模型下載與分離流程使用 [Ultimate Vocal Remover](https://github.com/Anjok07/ultimatevocalremovergui) 社群發布的模型，感謝 UVR 與其開發者。
Separation models come from the [Ultimate Vocal Remover](https://github.com/Anjok07/ultimatevocalremovergui) community. Credit to UVR and its developers.

## 程式套件 / Libraries and tools

| Component | Licence |
|---|---|
| [python-audio-separator](https://github.com/nomadkaraoke/python-audio-separator) | MIT |
| PyTorch | BSD-3-Clause |
| ONNX Runtime, ONNX | MIT, Apache-2.0 |
| NiceGUI | MIT |
| pywebview, SciPy, NumPy, soundfile, music21 | BSD |
| librosa, resampy | ISC |
| soxr | LGPL-2.1-or-later |
| swift-f0, torchfcpe, pretty_midi, mido, pydub, einops | MIT |
| yt-dlp | Unlicense |
| FFmpeg ([gyan.dev build](https://github.com/GyanD/codexffmpeg)) | GPL-3.0 |
| Python ([python-build-standalone](https://github.com/astral-sh/python-build-standalone)) | PSF and others |
| Inno Setup Traditional Chinese translation | See header of `installer/ChineseTraditional.isl` |

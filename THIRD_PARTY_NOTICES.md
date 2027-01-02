# 第三方元件與模型 / Third-party components and models

Vopre 本身以 GPL-3.0 授權；下列元件與模型**各自依其作者的條款**，不因此改變。
Vopre's own code is GPL-3.0. The components and models below **keep their own authors' terms**.

本儲存庫與程式檔不包含任何模型；模型在首次設定或使用時從原發布位置下載。
Neither the repository nor the program contains any model; models are downloaded from their publishers.

查詢日期 / Checked: 2026-12-17。「未聲明」表示查詢時沒有找到作者明示的授權，不代表可以自由使用。
"Not stated" means no explicit licence from the author was found. It does not mean free to use.

## 模型 / Models

| Model | Purpose | Authors | Licence of the weights |
|---|---|---|---|
| `model_bs_roformer_ep_317_sdr_12.9755.ckpt` (BS-RoFormer) | Vocals / instrumental | viperx | Not stated |
| `bs_roformer_karaoke_anvuew.ckpt` | Lead / harmony | anvuew | GPL-3.0 |
| `bs_leap_xe_voc.ckpt` (BS-RoFormer Leap Xe) | Vocals / instrumental (quality) | [pcunwa (unwa)](https://huggingface.co/pcunwa/BS-Roformer-Leap) | No licence file; the author [permits commercial and non-commercial use with credit](https://huggingface.co/pcunwa/BS-Roformer-Leap/discussions/4) |
| [Stem Fission](https://huggingface.co/facebook/stem-fission) `v1-Small` (opt-in) | Vocals / instrumental (custom mode) | Meta; its audio encoder derives from PupuM2D | MIT (both). Pinned to the revision in `local_models.py`. Checked 2027-01-02 |
| `mel_band_roformer_karaoke_gabox.ckpt` | Lead / harmony (quality) | [Gabox](https://huggingface.co/GaboxR67) | Not stated; credit "by Gabox" |
| `bs_roformer_male_female_by_aufr33_sdr_7.2889.ckpt` (opt-in duet) | Splits a male / female duet | aufr33 | Not stated. Checked 2026-12-29 |
| `model_mel_band_roformer_ep_0_sdr_7.9319_fixed.ckpt` (opt-in duet) | Splits any two singers | [DryPaintMan](https://huggingface.co/DryPaintMan/MelBandRoformer-Duet) | Not stated. Checked 2026-12-29 |
| `Kim_Vocal_2.onnx` | Vocals / instrumental (fast) | Kimberley Jensen, via UVR | Not stated |
| `UVR_MDXNET_KARA_2.onnx` | Lead / harmony (fast) | UVR community | Not stated |
| `UVR-DeEcho-DeReverb.pth` | De-reverb (fast) | FoxJoy, via UVR | Not stated |
| `dereverb_mel_band_roformer_anvuew_sdr_19.1729.ckpt` | De-reverb (high quality) | anvuew | Not checked yet |
| [beat_this](https://github.com/CPJKU/beat_this) `final0` | Beat detection | CPJKU | MIT |
| [GAME](https://github.com/openvpi/GAME) 1.0.3 | Lead vocal transcription | openvpi | [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/) ([author's statement](https://github.com/openvpi/GAME/issues/6)): non-commercial, share-alike for the weights; the author states it does not restrict the data processed with them |
| [Dettato](https://github.com/kobimusic/dettato) `dettato` + `dettato-evidence` (Hugging Face [`kobimusic/dettato`](https://huggingface.co/kobimusic/dettato), [`kobimusic/dettato-evidence`](https://huggingface.co/kobimusic/dettato-evidence)) | Harmony transcription (default) | KobiMusic | Apache-2.0 (package and weights). Pinned to the revisions listed in `backing_dettato.py`. Checked 2026-12-20 |
| [Basic Pitch](https://github.com/spotify/basic-pitch) | Harmony transcription (adds the notes Dettato misses) | Spotify | Apache-2.0 |
| [TiFA](https://github.com/openvpi/TIFA) `TIFA-1.0` (opt-in lyrics) | Forced lyric alignment | openvpi | [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/) ([v1.0.0 release notes](https://github.com/openvpi/TIFA/releases/tag/v1.0.0)): non-commercial, share-alike for the weights; the authors state it does not restrict the data processed with them. Upstream publishes PyTorch weights only; `tifa-1.0-onnx` is converted from them locally, so the converted files carry the same terms. Checked 2026-12-20 |
| [PinyinASR](https://github.com/Xiantaidu/PinyinASR) `v1.0.0` (opt-in lyrics) | Chinese pinyin singing ASR | Xiantaidu | Apache-2.0 (repository `LICENSE` and `NOTICE`; only the ONNX bundle is published). Checked 2026-12-20 |
| [RomajiASR](https://github.com/Xiantaidu/RomajiASR) `v1.0.0` (opt-in lyrics) | Japanese mora singing ASR | Xiantaidu | Apache-2.0; the `NOTICE` states it covers the released weights. Fine-tuned from [`prj-beatrice/japanese-hubert-base-phoneme-ctc`](https://github.com/prj-beatrice/japanese-hubert-base-phoneme-ctc), listed in that `NOTICE` as Apache-2.0. Checked 2026-12-20 |
| [kashi-g2p](https://github.com/Xiantaidu/kashi-g2p) `v1.1.0` (opt-in lyrics) | Japanese ONNX G2P | Xiantaidu | `model.onnx`: Apache-2.0. `lexicon.txz`: CC BY-SA 4.0, because it embeds JMdict/KANJIDIC2 data (see the upstream `THIRD_PARTY_NOTICES.md`). Checked 2026-12-20 |

模型下載與分離流程使用 [Ultimate Vocal Remover](https://github.com/Anjok07/ultimatevocalremovergui) 社群發布的模型，感謝 UVR 與其開發者。
Separation models come from the [Ultimate Vocal Remover](https://github.com/Anjok07/ultimatevocalremovergui) community. Credit to UVR and its developers.

## 程式套件 / Libraries and tools

| Component | Licence |
|---|---|
| [nsh](https://github.com/longbridge/nsh) (user interface) | Apache-2.0 |
| [Lucide](https://lucide.dev) icons (`crates/vopre-app/icons`) | ISC; some icons come from Feather, MIT. Full text in [`LICENSE-LUCIDE`](crates/vopre-app/icons/LICENSE-LUCIDE) |
| [python-audio-separator](https://github.com/nomadkaraoke/python-audio-separator) | MIT |
| [facebookresearch/stem-fission](https://github.com/facebookresearch/stem-fission) (vendored inference code; licences in `stem_fission_vendor/`) | MIT |
| [openvpi/TIFA](https://github.com/openvpi/TIFA) (vendored ONNX host pipeline, G2P converters & PyTorch-to-ONNX export helpers) | MIT |
| [Vocal2Midi](https://github.com/Xiantaidu/Vocal2Midi) (adapted smart quantization, GAME batching, vocal synth exporters, DirectML DXGI helper, Japanese lyric G2P front end, and lyric mapping logic; Copyright 2026 Xiantaidu) | Apache-2.0 |
| [HubertFA](https://github.com/wolfgitpr/HubertFA) (word/phoneme containers and Japanese mora G2P used by the aligner, via Vocal2Midi) | Apache-2.0 |
| [cpp-pinyin](https://github.com/wolfgitpr/cpp-pinyin) (Python port of the pinyin engine, via TIFA) | Apache-2.0 |
| [Janome](https://github.com/mocobeta/janome) (Japanese morphological tokenizer for word-grouped `08_Lyrics.txt` romaji; embeds MeCab-IPADIC) | Apache-2.0 (MeCab-IPADIC notice included in package) |
| Mandarin pinyin dictionaries (`cpp_pinyin/dicts/mandarin`), based on [CC-CEDICT](https://cc-cedict.org/wiki/) | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/); see the `License.txt` next to the files |
| PyTorch | BSD-3-Clause |
| ONNX Runtime, ONNX | MIT, Apache-2.0 |
| SciPy, NumPy, soundfile, music21 | BSD |
| librosa, resampy | ISC |
| soxr | LGPL-2.1-or-later |
| swift-f0, torchfcpe, pretty_midi, mido, pydub, einops | MIT |
| yt-dlp | Unlicense |
| [Deno](https://github.com/denoland/deno) | MIT |
| FFmpeg ([gyan.dev build](https://github.com/GyanD/codexffmpeg)) | GPL-3.0 |
| Python ([python-build-standalone](https://github.com/astral-sh/python-build-standalone)) | PSF and others |

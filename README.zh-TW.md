![Vopre Banner](assets/banner.png)

[English](README.md) | **繁體中文**

# Vopre

簡易**人聲**分軌與**人聲** MIDI 輔助工具（獨立桌面應用程式）。協助音樂創作者與翻唱愛好者離線將歌曲拆分為**伴奏、主唱、和聲**，並將主唱與和聲轉換為 MIDI 及多種 DAW 專案格式（`.dawproject`、`.rpp`、`.musicxml`）。

**MIDI 只轉人聲**（主唱與和聲）。伴奏是一整軌音檔：不會再拆成鼓、貝斯等樂器，也不會產生樂器的 MIDI。

> ※ 本工具所有 AI 分軌與轉譜產出皆**僅供參考**，實際音高、節拍與和聲編排仍建議依個人聽感手動微調。

![Vopre 主畫面](docs/screenshot.zh-TW.png)

---

## 介面功能

- **三種介面語言**：繁體中文、English、日本語，右上角切換。
- **模型隨選安裝**：尚未安裝的選項會標示「需下載」，點選後確認大小即可下載，可取消、可重試。
- **桌面視窗**：雙擊即開，不需要瀏覽器；左側為來源、分軌與 MIDI 選項面板，右側顯示進度與結果，右上角可開啟 AI 模型庫（各欄位皆可點擊排序）。
- **兩種流程**：「新歌曲」（YouTube 連結或本機 WAV／FLAC／MP3）與「已處理的歌曲」（只重做 MIDI）。
- **三軌試聽**：處理完直接試聽伴奏、主唱、和聲（一次只播一軌），再下載 `.zip`。
- **安全取消**：按「取消處理」後，目前步驟做完就停止；已完成的分軌快取會保留。
- **淺色／深色主題**：淺色微暖、深色冷調藍灰，右上角切換，下次啟動沿用（存在 `settings.toml`）。
- **轉調與智慧量化**：以每 4 秒一段追蹤調性，音符會對齊各段落的調內音；節奏量化依音樂結構而不是死板的格線。
- **引擎已支援、介面尚未開放**：平衡版分軌方案、選配的中／日文歌詞對齊，以及 DirectML（AMD／Intel 顯卡）加速。

---

## 快速開始

**AI 模型是在你自己的電腦上執行的。** 歌曲不用上傳、不限次數，但需要安裝的東西很大，網路慢時可能超過一小時。

| 版本 | 占用空間 | 安裝時需要的可用空間 | 處理 3 分鐘的歌 |
|---|---|---|---|
| 顯卡版（NVIDIA，需新版驅動） | 約 8 GB | 14 GB | 約 50 秒 |
| CPU 版（任何電腦） | 約 3 GB | 5 GB | 約 6 分鐘 |

以 RTX 4070 Ti 的電腦、快速版模型實測（高品質約 2 倍多），其他電腦會不同。RTX 50 系列尚未實測。

> **本分支正在改寫程式**：改用 Rust 原生介面（gpui），由程式自己管理資料夾，AI 運算交給 Python 背景程序（sidecar）。不會在系統裡安裝任何東西，全部放在你選的資料夾中。舊的安裝精靈與 NiceGUI 視窗在本分支已移除；新介面（`vopre-app`）已可使用，但仍在初期階段。架構說明見 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

### 開發

需要 [Rust](https://rustup.rs/)。Python、uv、FFmpeg 與模型都會下載到資料夾裡。

```powershell
cargo run -p vopre-app                      # 主程式；第一次執行會詢問資料夾位置（預設 ~\.vopre）
```

也可以用命令列做同樣的事（資料夾預設為主程式記住的位置，否則是 `~\.vopre`）：

```powershell
cargo build -p vopre-cli
$env:VOPRE_DATA_DIR = "D:\VopreData"        # 可省略；任何資料夾，可在其他磁碟
.\target\debug\vopre-cli setup              # uv、FFmpeg、Python 環境（自動判斷顯卡版或 CPU 版）
.\target\debug\vopre-cli models --sep fast --game small
.\target\debug\vopre-cli run --file song.flac --formats dawproject,rpp
.\target\debug\vopre-cli run --song "song"  # 只重做 MIDI
```

`vopre-cli run` 會先下載缺少的模型。加 `--dev`（主程式：debug 版加 `--dev`，或設定 `VOPRE_DEV_SIDECAR=1`）會直接執行本資料夾 `sidecar/` 裡的 Python 程式（而不是內建在執行檔裡的版本）；加 `-v` 會顯示引擎的紀錄（一律寫在 `<資料夾>\logs\sidecar.log`）。按 Ctrl+C 會在目前步驟完成後取消，再按一次立即停止。

Python 部分：`cd sidecar; uv sync --extra cu128`（或 `--extra cpu`），再執行 `uv run pytest`。

## 分軌品質怎麼選

| | 快速 | 高品質 |
|---|---|---|
| 3 分鐘的歌（顯卡版） | 約 1 分鐘 | 約 2 分半 |
| 模型大小 | 約 120 MB | 約 800 MB（第一次選用時下載） |
| 伴奏 | 好 | 差不多 |
| 主唱 | 有時混進和聲或雜音 | 比較乾淨 |
| 和聲 | 容易偏小聲、缺漏 | 明顯比較完整 |
| 適合 | 做伴奏、先試聽 | 扒和聲、用 MIDI 編曲 |

時間是在 RTX 4070 Ti 上實測；音質差異是用一首歌比較的結果，不同歌曲會不一樣。CPU 版跑高品質的時間沒有量過，會慢很多。

| 用途 | 快速 | 高品質 |
|---|---|---|
| 全人聲／伴奏 | `Kim_Vocal_2.onnx` (~67 MB) | `model_bs_roformer_ep_317_sdr_12.9755.ckpt` (~610 MB) |
| 主唱／和聲 | `UVR_MDXNET_KARA_2.onnx` (~53 MB) | `bs_roformer_karaoke_anvuew.ckpt` (~204 MB) |
| 去混響（可關閉，只給主唱轉 MIDI 用） | `UVR-DeEcho-DeReverb.pth` (~213 MB) | `dereverb_mel_band_roformer_anvuew_sdr_19.1729.ckpt` (~871 MB) |
| 拍點偵測 | `beat_this-final0.ckpt` (~77 MB) | 同左 |

引擎另有**平衡版**（`UVR-MDX-NET-Voc_FT.onnx` + `UVR_MDXNET_KARA_2.onnx`，全 ONNX）；在主程式裡可用「自訂」選這兩個模型。

---

## 產出內容

每首歌輸出在 `outputs\<歌名>\`：

| 檔案 | 說明 |
|---|---|
| `01_Instrumental.wav`、`02_Main_Vocal.wav`、`03_Backing_Vocal.wav` | 伴奏、主唱、和聲分軌 |
| `04_Main_Vocal.mid` | 主唱 MIDI（只有人聲，沒有樂器） |
| `05_Backing_Vocal.mid` | 和聲 MIDI，每個聲部一軌（`Backing_Voice_1` 為最高聲部） |
| `06_Song_Info.txt` | 歌曲資訊 |
| `<歌名>.dawproject` / `.rpp` / `07_Score_Melody.musicxml` | 依勾選的格式匯出（`.dawproject` 支援 Bitwig、Studio One、Cubase 14+；Logic／Ableton／FL Studio 可直接將分軌與 MIDI 拖入專案於 0:00 對齊） |
| `<歌名>_CoverPack.zip` | 以上全部打包（`.dawproject` 除外，它已內含分軌） |

**第一小節對齊格線**：所有 WAV 與 MIDI 最前面都補了同樣長度的靜音（不超過一小節），讓歌曲的第一個強拍剛好落在小節線上。全部檔案從 0 秒開始擺放，DAW 的小節格線就會和音樂對齊。

**同名不同歌**：兩個來源不同但名稱相同的歌曲（例如兩個都叫 `audio.mp3` 的不同檔案），第二個會存成 `歌名_2`、第三個 `歌名_3`……

---

開發者可參考[系統架構](docs/ARCHITECTURE.md)（英文）。

## 授權與出處

Vopre 是開源軟體，採用 [GPL-3.0](LICENSE)。Copyright (C) 2026 resin0000。散布本程式或修改版時，必須以相同授權開源、保留 [NOTICE](NOTICE)，並標明出自 resin0000 與本儲存庫連結。

AI 模型與第三方套件依各自作者的條款，列在 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。請注意 GAME 模型權重限非商業使用（CC BY-NC-SA 4.0），部分分離模型作者未聲明授權。感謝 Ultimate Vocal Remover 與其開發者，以及所有模型作者。

### macOS

目前架構（Rust + GPUI + Python sidecar）本身支援跨平台，macOS 版編譯與實測準備中。

## 使用範圍與免責聲明

1. **使用者責任**：請只處理你有權使用的歌曲；從 YouTube 下載須遵守 YouTube 的服務條款。未經授權發布他人音樂屬於侵權。
2. **準確性聲明**：AI 分軌與轉譜結果僅供參考，不保證完全精準或無誤差。
3. **著作權與責任自負**：本工具僅提供離線運算與格式轉換，不提供亦不儲存受版權保護之音樂內容。使用者應自行確保輸入來源合法；因使用本工具所衍生之版權爭議或任何直接、間接損失，概由使用者自行承擔。
4. **現況提供（AS-IS）**：本軟體以現況提供，不附帶任何明示或默示擔保；第三方開源元件（如 FFmpeg、PyTorch 等）之授權條款歸屬於各原開發團隊。

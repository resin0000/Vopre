![Vopre Banner](assets/banner.png)

[English](README.md) | **繁體中文**

# Vopre

獨立桌面版**人聲分軌與人聲 MIDI 製作工具**。在自己電腦上離線將歌曲拆分為**伴奏、主唱、和聲**，並把主唱與和聲轉為 MIDI 與常見 DAW 專案格式。

**MIDI 僅轉換人聲**（主唱與和聲）；伴奏維持單一音軌，不會拆分成鼓、貝斯或其他樂器，也不會產生樂器 MIDI。

> 所有 AI 分軌與轉譜結果皆**僅供參考**，實際音高、節奏與和聲建議依聽感微調。

![Vopre 主畫面](docs/screenshot.zh-TW.png)

---

## 目前功能

- **原生桌面介面（Rust + GPUI）**：雙欄設計（左側為來源、分軌、MIDI 與歌詞選項面板；右側顯示進度與結果），內建 Windows 執行檔圖示、標題列圖示與完成／失敗提示音效（可關閉）。
- **三種介面語言**：繁體中文、English、日本語，右上角即時切換。
- **淺色／深色主題**：淺色為微暖灰階，深色為冷調藍灰，右上角切換並自動保存於 `settings.toml`。
- **三種輸入來源**：
  - 本機音檔（WAV / FLAC / MP3）
  - YouTube 連結（自動下載音訊後處理）
  - 已處理的歌曲（保留既有分軌快取，僅重新產生 MIDI 與匯出檔）
- **官方伴奏輔助分離（選用）**：提供原版伴奏時，會先進行時間對齊與音量匹配反相相減（相位抵銷），再交由 AI 模型清理殘留，並直接輸出原版高音質伴奏。
- **AI 模型庫與手動自訂**：
  - 右上角開啟「AI 模型庫」，支援搜尋、依步驟或已安裝篩選，且六個欄位（**名稱、架構、分軌、人聲 SDR、大小、狀態**）皆可點擊切換升／降序。
  - 提供「自動」（**效率／平衡／品質**，預設**平衡**）與「手動」模式，可逐一指定第 1 步（人聲／伴奏）、第 2 步（主唱／和聲）、第 3 步（去混響：**關／少量／大量**，僅供轉 MIDI 使用），並支援儲存、改名與刪除預設集。
  - 缺少的模型會自動顯示需下載大小，可隨時取消與重試。
- **人聲 MIDI 轉譜與智慧量化**：
  - 主唱使用 [GAME](https://github.com/openvpi/GAME)（支援標準／精細／最精細）。
  - 和聲預設使用 [Dettato](https://github.com/kobimusic/dettato)（搭配排名可信度力度與 Basic Pitch 高把握補音；設 `VOPRE_BACKING_ENGINE=basic_pitch` 可切回純 Basic Pitch），透過束搜尋自動估計（1～4 部）或手動指定（0～4 部）並拆分聲部。
  - 內建轉調追蹤與節奏對齊（支援智慧／柔和／關閉與 `1/16`、`1/32`、`1/64` 格線；**預設關閉**，啟用時建議強度為 `0.3`；若開啟歌詞對齊，主唱會略過量化以保持歌詞時間對齊）。
- **歌詞對齊與 `08_Lyrics.txt`（選用）**：
  - 支援**日文**（`RomajiASR` + `kashi-g2p` + `TiFA` + `Janome`）與**中文**（`PinyinASR` + `TiFA` + `cpp-pinyin`），可將歌詞對齊寫入 `04_Main_Vocal.mid`。
  - 貼入參考歌詞時會輔助對齊並逐行匯出 `08_Lyrics.txt`，可勾選在每行下方標註拼音（日文以詞為單位輸出羅馬拼音並保留英文等非日文原文大小寫；中文維持逐字拼音並保留夾雜英文原貌）。
- **DAW 專案匯出**：
  - `.dawproject`：支援 Bitwig Studio、Studio One、Cubase 14+
  - `.rpp`：REAPER 專案檔
  - `.musicxml`：供 MuseScore、Dorico 等打譜軟體使用
  - Logic Pro、Ableton Live、FL Studio：直接將輸出資料夾中的分軌音檔與 MIDI 一併拖入專案，從 `0:00` 開始擺放即會自動對齊（所有檔案皆已補上相同長度的前置空白，使第一強拍對齊小節線）。
- **安全取消**：處理中取消會在目前步驟完成後停止，已完成的分軌快取會保留。
- **硬體加速**：偵測到 NVIDIA GPU 時自動啟用 CUDA 加速，否則退回 CPU 模式。

---

## 輸出檔案

每首歌曲會輸出至 `<data>\songs\<歌名>\`（預設 `<data>` 為 `~\.vopre`，亦可於介面自訂預設輸出資料夾）：

| 檔案 | 說明 |
|---|---|
| `01_Instrumental.wav`、`02_Main_Vocal.wav`、`03_Backing_Vocal.wav` | 伴奏、主唱、和聲分軌 |
| `04_Main_Vocal.mid` | 主唱 MIDI（僅人聲；啟用歌詞對齊時一併嵌入歌詞） |
| `05_Backing_Vocal.mid` | 和聲 MIDI，每個聲部獨立一軌（`Backing_Voice_1` 為最高聲部） |
| `06_Song_Info.txt` | BPM、調性、轉調段落、前置空白與和聲聲部數等摘要 |
| `<歌名>.dawproject` / `.rpp` / `07_Score_Melody.musicxml` | 依勾選的格式匯出 |
| `08_Lyrics.txt` | 逐行歌詞與選用羅馬拼音／漢語拼音（有貼入參考歌詞時產生） |

---

## 跨平台狀態

- **Windows**：目前主要使用與測試平台。
- **macOS**：整體架構（Rust + GPUI + Python sidecar）支援跨平台，macOS 版編譯與實測準備中。

---

## 開發方式

需求：[Rust](https://rustup.rs/)。Python、uv、FFmpeg 與 AI 模型都會下載到你選擇的資料夾（預設 `~\.vopre`，路徑記錄於 `vopre.toml`），不會污染系統環境。

```powershell
# 啟動桌面應用程式（加 -- --dev 可直接讀取工作目錄中的 sidecar/）
cargo run -p vopre-app

# 執行 Rust workspace 測試
cargo test

# 編譯 release 版執行檔
cargo build --release -p vopre-app
```

命令列工具（`vopre-cli`）：

```powershell
cargo build -p vopre-cli
.\target\debug\vopre-cli setup
.\target\debug\vopre-cli models --list
.\target\debug\vopre-cli run --file song.flac --formats dawproject,rpp
.\target\debug\vopre-cli run --song "song"   # 僅重做 MIDI
```

Python sidecar：

```powershell
cd sidecar
uv sync --extra cu128   # 或 --extra cpu
uv run pytest
```

架構說明請參考 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

---

## 授權與致謝

Vopre 為開源軟體，採用 [GPL-3.0](LICENSE) 授權。Copyright (C) 2026 resin0000。散布本程式或修改版時，請保留相同授權與 [NOTICE](NOTICE)。

AI 模型與第三方套件依各自授權條款，詳見 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

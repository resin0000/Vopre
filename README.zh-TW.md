<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/banner-minimal-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="assets/banner-minimal-light.png">
  <img alt="Vopre Banner" src="assets/banner-minimal-light.png">
</picture>

[English](README.md) | **繁體中文**

# Vopre

獨立桌面版**人聲分軌與人聲 MIDI 製作工具**。在自己電腦上離線將歌曲拆分為**伴奏、主唱、和聲**，並支援 **MMO（伴奏＋和聲）** 輸出、人聲轉 MIDI、歌詞對齊與常見 DAW 專案格式匯出。

**MIDI 僅轉換人聲**（主唱與和聲）；伴奏維持單一音軌，不會拆分成鼓、貝斯或其他樂器，也不會產生樂器 MIDI。

> 所有 AI 分軌與轉譜結果皆**僅供參考**，實際音高、節奏與和聲建議依聽感微調。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshot.zh-TW.dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshot.zh-TW.light.png">
  <img alt="Vopre 主畫面" src="docs/screenshot.zh-TW.light.png">
</picture>

---

## 主要功能

- **原生桌面介面（Rust + GPUI）**：雙欄工作區（左側設定來源、分軌、BPM、MIDI、歌詞與匯出格式；右側即時顯示**輸出流程預覽**、**運算裝置控制**、進度與結果），頂部提供**三軌分離**、**MMO (Inst + Backing)** 與**設定**分頁。
- **五種介面語言**：繁體中文、简体中文、English、日本語、한국어（於**設定**切換）。
- **淺色／深色主題**：淺色為微暖灰階，深色為冷調藍灰，於右上角即時切換並保存於 `settings.toml`。
- **兩種主要模式**：
  - **三軌分離**：拆出伴奏、主唱與和聲三軌，並可選用人聲轉 MIDI（預設關閉，只做分軌時更快速）。
  - **MMO (Inst + Backing)**：去除主唱並將伴奏與和聲合併為可直接開唱的 MMO 伴奏檔。
- **三種輸入來源**：
  - 本機音檔（`WAV` / `FLAC` / `MP3`）
  - YouTube 連結（自動下載音訊後處理）
  - 已處理的歌曲（沿用既有分軌快取，僅重新產生 MIDI 與匯出檔）
- **官方伴奏輔助分離（選用）**：可貼上官方伴奏 YouTube 連結或選擇本機檔案，先進行時間對齊與音量匹配反相相減（相位抵銷），再交由 AI 模型清理殘留，並直接保留原版高音質伴奏作為輸出。
- **隨選下載的 AI 模型庫與手動自訂**：
  - 初次設定只會下載所選檔位的分離模型；去混響、MIDI 轉譜、節拍與歌詞模型會在首次使用到對應功能時自動補下載。
  - 右上角開啟**模型庫**，支援搜尋、依步驟或已安裝狀態篩選、點擊任意欄位排序（名稱、架構、分軌、人聲 SDR、大小、狀態），以及完整刪除模型（包含解壓資料夾）。
  - 提供**自動**（**效率／平衡／品質**）與**手動**模式，可逐一指定各步驟模型與 MIDI 專用去混響（**關／少量／大量**），並支援儲存、改名與刪除預設集。
- **BPM、人聲轉 MIDI 與智慧量化**：
  - **BPM**：設為 `0` 自動偵測（自動取最接近整數），或手動輸入精確數值（支援小數）。
  - 主唱轉譜使用 [GAME](https://github.com/openvpi/GAME)（`Small / Medium / Large`）。
  - 和聲轉譜（實驗性功能）預設使用 [Dettato](https://github.com/kobimusic/dettato)（搭配排名可信度與 Basic Pitch 補音；設 `VOPRE_BACKING_ENGINE=basic_pitch` 可切回純 Basic Pitch），透過束搜尋自動估計（1～4 部）或手動指定（0～4 部）並拆分聲部。
  - 內建調性與轉調追蹤，以及節奏對齊（支援智慧／柔和／關閉與 `1/16`、`1/32`、`1/64` 格線；**預設關閉**，啟用時建議強度 `0.3`；開啟歌詞對齊時主唱會略過量化以保持歌詞對齊）。
- **歌詞對齊與 `08_Lyrics.txt`（選用）**：
  - 支援**日文**（`RomajiASR` + `kashi-g2p` + `TiFA` + `Janome`）與**中文**（`PinyinASR` + `TiFA` + `cpp-pinyin`），可將歌詞對齊寫入 `04_Main_Vocal.mid`。
  - 貼入參考歌詞時會輔助對齊並逐行匯出 `08_Lyrics.txt`，可勾選在每行下方標註拼音（日文以詞為單位輸出羅馬拼音並保留英文等非日文原文大小寫；中文逐字輸出漢語拼音並保留夾雜英文原貌）。
- **DAW 專案與樂譜匯出（選填）**：
  - `.dawproject`：支援 Bitwig Studio、Studio One、Cubase 14+
  - `.rpp`：REAPER 專案檔
  - `.musicxml`：供 MuseScore、Dorico 等打譜軟體使用
  - Logic Pro、Ableton Live、FL Studio：直接將輸出資料夾中的分軌音檔與 MIDI 一併拖入專案並對齊 `0:00` 即可自動對拍（所有檔案皆已補上相同長度的前置空白，使第一強拍對齊小節線）。
- **硬體加速與負載控制**：
  - 支援 Windows **NVIDIA CUDA** 與 macOS **Apple MPS** 硬體加速，右側面板可直接切換**GPU 加速／僅用 CPU**，並透過滑桿調整 **GPU 負載上限**。
- **安全取消與快取管理**：處理中取消會在目前步驟完成後停止並保留已完成的分軌快取；亦可隨時於**設定**中清除快取。

---

## 輸出檔案

每首歌曲會輸出至 `<data>\songs\<歌名>\`（預設 `<data>` 為 `~\.vopre`，可於**設定**修改預設路徑，或於主畫面點擊「本次改存到…」單次指定）：

| 檔案 | 說明 |
|---|---|
| `01_Instrumental.wav`、`02_Main_Vocal.wav`、`03_Backing_Vocal.wav` | 伴奏、主唱、和聲分軌（MMO 模式輸出合併後的伴奏＋和聲檔） |
| `04_Main_Vocal.mid` | 主唱 MIDI（僅人聲；啟用歌詞對齊時一併嵌入歌詞） |
| `05_Backing_Vocal.mid` | 和聲 MIDI，每個聲部獨立一軌（`Backing_Voice_1` 為最高聲部） |
| `06_Song_Info.txt` | BPM、調性、轉調段落、前置空白與和聲聲部數等摘要 |
| `<歌名>.dawproject` / `.rpp` / `07_Score_Melody.musicxml` | 依勾選的格式匯出 |
| `08_Lyrics.txt` | 逐行歌詞與選用羅馬拼音／漢語拼音（有貼入參考歌詞時產生） |

---

## 下載與安裝

### Windows

1. 前往 [**最新版本（Latest Release）**](https://github.com/resin0000/Vopre/releases/latest) 頁面（或至 [GitHub Releases](https://github.com/resin0000/Vopre/releases) 查看所有版本）。
2. 往下捲動到 **Assets** 區塊，點擊下載 **`vopre.exe`**。
3. 將 `vopre.exe` 放到任意資料夾，直接雙擊執行即可。
4. 首次啟動時會引導選擇資料夾（預設 `~\.vopre`），並自動在該處安裝獨立的 Python / uv / FFmpeg 環境與分離模型，不會污染系統環境。

> 若 Windows SmartScreen 跳出「Windows 已保護您的電腦」提示，請點選「**其他資訊 → 仍要執行**」（目前尚未購買程式碼簽章）。

### macOS

整體架構（Rust + GPUI + Python sidecar，支援 Apple MPS）為跨平台設計，macOS 版打包與實測準備中。

---

## 開發方式

需求：[Rust](https://rustup.rs/)。Python、uv、FFmpeg 與 AI 模型都會下載到你選擇的資料夾（預設 `~\.vopre`，路徑記錄於 `vopre.toml`）。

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

架構與通訊協定說明請參考 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) 與 [docs/SIDECAR_PROTOCOL.md](docs/SIDECAR_PROTOCOL.md)。

---

## 免責聲明

- **音檔使用責任由使用者自負**：Vopre 為個人學習、練習與翻唱準備用途的工具。請僅處理您擁有權利或已獲授權的歌曲，並遵守您所在地的著作權法規。
- **輸出檔案仍屬原曲衍生物**：分離出的音軌、MMO 混音、MIDI 與歌詞檔仍包含或重製受著作權保護的內容，未經權利人同意，請勿公開發布、分享或販售。
- **YouTube 連結**：從 YouTube 下載內容須遵守 YouTube 服務條款，請僅用於您有權下載的內容。
- **無從屬關係**：Vopre 與 YouTube、任何唱片公司、歌手，以及所使用 AI 模型的作者均無任何關聯，也未獲其背書。
- **不提供任何擔保**：依 [GPL-3.0](LICENSE) 授權條款，本軟體依「現狀」提供，不附任何擔保。AI 分軌與轉譜結果可能有誤；對於任何損失或損害，以及您如何使用本軟體或其輸出內容，作者概不負責。

---

## 授權與致謝

Vopre 為開源軟體，採用 [GPL-3.0](LICENSE) 授權。Copyright (C) 2026 resin0000。散布本程式或修改版時，請保留相同授權與 [NOTICE](NOTICE)。

AI 模型與第三方套件依各自授權條款，詳見 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

### 特別感謝

- **[phoxwupsh](https://github.com/phoxwupsh)**：主導 Rust 重寫，建立 Rust workspace、無介面的 Python sidecar 與其 JSON-RPC 通訊協定，以及 Vopre 所依據的第一版 GPUI 桌面應用程式。

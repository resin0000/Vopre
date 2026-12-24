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

## 為什麼選擇 Vopre

### 🎤 一個軟體，取代一整套流程

想要一首歌的伴奏、和聲分軌與 MIDI，過去通常得這樣做：

1. 用下載工具把 YouTube 影片存成音檔
2. 開分離軟體，先把人聲和伴奏分開
3. 再跑一次分離，把主唱和和聲拆開（還得自己找適合的模型）
4. 用另一套轉譜工具把人聲轉成 MIDI
5. 打開 DAW，把每個檔案拖進去，一個一個手動對齊拍子
6. 想要歌詞的話，再另外找工具對齊

**在 Vopre 裡，只要貼上連結、按下「開始處理」。** 下載、分離、轉譜、對齊、匯出 DAW 專案，全部在同一個視窗裡自動完成，最後得到一個整理好的資料夾。

| | 傳統做法 | Vopre |
|---|---|---|
| 需要的軟體 | 下載工具、分離軟體、轉譜工具、DAW…… | **一個** |
| 操作步驟 | 每一步都要手動匯出、匯入、命名 | **貼上連結 → 開始處理** |
| 模型選擇 | 自己研究哪個模型適合哪一步 | **選「效率／平衡／品質」即可** |
| 拍子對齊 | 在 DAW 裡手動拖動對齊 | **拖進去對齊 `0:00` 就對拍** |
| 再做一次 | 從頭再跑一遍 | **直接沿用，幾秒完成** |

### 🙌 不需要任何技術背景

- **下載即用**：只有一個 `vopre.exe`，雙擊就能開始。不用安裝 Python、不用打指令、不用設定環境。
- **第一次開啟有引導**：選好語言和資料夾，其餘需要的東西都會自動準備好。
- **不必懂 AI 模型**：自動模式只要選「效率」、「平衡」或「品質」，Vopre 會幫你挑好每一步要用的模型。想自己調整的進階使用者，也可以切到手動模式逐步指定。
- **看得懂的流程預覽**：開始前，右側會列出這次會做哪些步驟、輸出哪些檔案；處理中會逐步顯示進度與已花費的時間，你隨時知道它正在做什麼。
- **做完會通知你**：處理完成會播放提示音，可以先去做別的事。

### 🎯 做出來就能直接用

- **檔名清楚、照順序排好**：`01_伴奏`、`02_主唱`、`03_和聲`、`04_主唱 MIDI`……打開資料夾一眼就知道每個檔案是什麼。
- **直接開啟的 DAW 專案**：可匯出 REAPER、Bitwig、Studio One、Cubase 的專案檔，打開就是排好軌道、對好拍子的狀態。
- **練唱用的 MMO 伴奏**：一鍵去掉主唱，保留伴奏與和聲，還能調整和聲大小聲，輸出成一個檔案就能直接開唱。
- **和聲自動分部**：和聲 MIDI 會自動拆成多個聲部，每部一軌，想練哪一部就聽哪一部。
- **附上歌曲資訊**：BPM、調性、轉調位置一併整理成文字檔，扒譜、編曲、練唱都用得到。

### 🔁 越用越順手

- **做過的歌隨時再來**：想再聽聽各音軌、改 MIDI 設定、換匯出格式，或從三軌分離改做 MMO 伴奏，都不用重新分離，選「已處理的歌曲」就能直接沿用。
- **記住你的習慣**：常用的設定可以存成預設集，下次一鍵套用；上次的選項也會自動保留。
- **自己照顧自己**：快取會自動清理、更新只要按一下，不用自己管理硬碟空間或到處找新版本。

### 🌏 每個人都能用

- **五種語言介面**：繁體中文、简体中文、English、日本語、한국어，第一次開啟就能選擇。
- **中日文歌詞支援**：日文與中文歌詞可自動對齊到旋律上，還能附上羅馬拼音或漢語拼音，學唱外語歌更輕鬆。
- **配合你的電腦**：有獨立顯卡就自動加速；沒有的話也能用 CPU 處理。GPU 負載可以調低，處理時電腦照樣能做別的事。

---

## 主要功能

- **原生桌面介面（Rust + nsh）**：雙欄工作區（左側設定來源、分軌、BPM、MIDI、歌詞與匯出格式；右側即時顯示**輸出流程預覽**、**運算裝置控制**、進度與結果），頂部提供**三軌分離**、**MMO (Inst + Backing)** 與**設定**分頁。
- **五種介面語言**：繁體中文、简体中文、English、日本語、한국어（首次啟動時選擇，之後可於**設定**切換）。
- **淺色／深色主題**：淺色為微暖灰階，深色為冷調藍灰，於右上角即時切換並保存於 `settings.toml`。
- **兩種主要模式**：
  - **三軌分離**：拆出伴奏、主唱與和聲三軌，並可選用人聲轉 MIDI（預設關閉，只做分軌時更快速）。
  - **MMO (Inst + Backing)**：去除主唱並將伴奏與和聲合併為可直接開唱的 MMO 伴奏檔。
- **三種輸入來源**：
  - 本機音檔（`WAV` / `FLAC` / `MP3`）
  - YouTube 連結（自動下載音訊後處理）
  - 已處理的歌曲（選了就能直接試聽；沿用既有分軌快取，僅重新產生 MIDI 與匯出檔）
- **官方伴奏輔助分離（選用）**：可貼上官方伴奏 YouTube 連結或選擇本機檔案，先進行時間對齊與音量匹配反相相減（相位抵銷），再交由 AI 模型清理殘留，並直接保留原版高音質伴奏作為輸出。
- **隨選下載的 AI 模型庫與手動自訂**：
  - 初次設定只會下載所選檔位的分離模型；去混響、MIDI 轉譜、節拍與歌詞模型會在首次使用到對應功能時自動補下載。
  - 右上角開啟**模型庫**，支援搜尋、依步驟或已安裝狀態篩選、點擊任意欄位排序（名稱、架構、分軌、人聲 SDR、大小、狀態），以及完整刪除模型（包含解壓資料夾）。
  - 提供**自動**（**效率／平衡／品質**）與**手動**模式，可逐一指定各步驟模型與 MIDI 專用去混響（**關／少量／大量**），並支援儲存、改名與刪除預設集。
- **BPM、人聲轉 MIDI 與智慧量化**：
  - **BPM**：設為 `0` 自動偵測（自動取最接近整數），或手動輸入精確數值（支援小數）。偵測成一半或兩倍時，用 **×2** 或 **÷2** 即可以正確的速度重做，Vopre 會記住這首歌修正後的速度。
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
- **安全取消與快取管理**：處理中取消會在目前步驟完成後停止並保留已完成的分軌快取；快取超過上限（預設 200 MB，可於**設定**調整或關閉）時會自動清理最久未使用的歌曲，也可隨時手動清除。
- **一鍵更新**：有新版本時於**設定**按下「下載並更新」，自動下載、驗證並重新啟動。

---

## 設計特色

Vopre 的介面看起來單純，背後則有不少為了「穩、省、乾淨」所做的設計：

### 🧩 架構：原生介面 × Python AI 引擎
- **各用最適合的語言**：介面以 **Rust + [nsh](https://github.com/longbridge/nsh)** 撰寫，原生執行、啟動快、記憶體佔用低；AI 處理留在 Python 生態（PyTorch、audio-separator 等），交由獨立的 **sidecar** 程序執行。
- **有版本管理的通訊協定**：兩者透過 stdio 上的 **JSON-RPC** 溝通，協定帶有版本號，進度、取消與錯誤都有明確定義（見 [docs/SIDECAR_PROTOCOL.md](docs/SIDECAR_PROTOCOL.md)）。
- **不留殘餘程序**：Windows 上 sidecar 掛在 **Job Object** 底下，主程式一結束，引擎與它啟動的所有子程序都會被系統一併關閉，不會有吃著 GPU 的殭屍程序。
- **互斥的工作狀態**：處理歌曲與模型庫共用一個活動狀態，處理中不能刪除或下載模型，下載模型時也不能開始處理，避免模型被抽換。

### 📦 引擎內嵌與「雙指紋」環境
- **引擎隨執行檔內建**：sidecar 的 Python 原始碼在編譯時就嵌入 `vopre.exe`，首次啟動解出到資料夾，不需要另外下載程式碼。
- **程式碼與套件分開計算指紋**：
  - `SOURCE_HASH` 只看程式碼，決定要解出哪一份 sidecar；
  - `DEPS_HASH` 只看 `pyproject.toml` 與 `uv.lock`，用來替 Python 環境命名。

  因此只改程式碼的更新**幾秒內就能使用**；只有相依套件真的變動時，才會重建數 GB 的 PyTorch 環境。
- **可重現的環境**：以 [uv](https://github.com/astral-sh/uv) 依 `uv.lock` 安裝（`--frozen`），每台電腦裝到的套件版本完全相同；發佈腳本也會在 `uv.lock` 與 `pyproject.toml` 不同步時拒絕發佈，避免讓使用者無故重建環境。

### 🔒 單一資料夾、零系統污染
- **所有東西關在一個資料夾**：透過 `UV_CACHE_DIR`、`UV_PYTHON_INSTALL_DIR`、`UV_NO_CONFIG` 等設定，Python 本體、套件快取、虛擬環境、模型、歌曲快取與設定都存放在使用者指定的資料夾；不寫入 Windows 登錄檔（PEP 514），也不受使用者自己的 uv／Python 設定影響。
- **可攜的指標檔**：資料夾位置記錄在執行檔旁的 `vopre.toml`（或 `~/.vopre/vopre.toml`），位於程式資料夾內的路徑會以相對路徑儲存，整包搬移也能繼續使用。
- **硬連結省空間**：uv 以硬連結從快取建立環境，多個環境共用相同檔案，不會重複佔用空間。

### 🎵 歌曲快取的身分辨識
- **以來源辨識，而非歌名**：每首歌以來源識別碼（`source_id`）辨識；同名但來源不同的歌會自動編號為「歌名_2」「歌名_3」，永遠不會互相覆蓋。
- **快取與輸出分離**：快取固定放在資料夾的 `cache/songs/`，不論輸出到哪裡都共用同一份；換輸出資料夾、只重做 MIDI、或改做 MMO 伴奏都能直接沿用。
- **輸出資料夾標記檔**：每個輸出資料夾留有一個小小的 `.vopre.json`。即使快取已被清除，Vopre 仍認得根目錄的分軌是「已補前置空白的成品」，不會在重做 MIDI 時再補一次空白，也不會覆蓋不是自己建立的資料夾。你用 ×2 或 ÷2 修正過的速度也記在這裡：清除快取後仍會保留，刪除歌曲時則一併清除。
- **無損精簡**：快取分軌以 24-bit FLAC 儲存，比 WAV 省約一半空間；舊版的快取配置會在用到時自動搬移到新位置。

### ⏱️ 一條時間軸對齊所有輸出
- **原始分軌與成品分開保存**：快取保留未補空白的原始分軌作為重算依據；交給使用者的分軌、MIDI 與 DAW 專案則一律補上相同長度的前置空白，讓第一強拍落在小節線上。
- **跨 DAW 一致**：所有檔案共用同一條時間軸，不論是匯出的 `.dawproject`／`.rpp`，還是手動拖進 Logic、Ableton、FL Studio，對齊 `0:00` 即可對拍。

### 🛡️ 「寫到一半」永遠不會被當成完成
- **下載**：先寫入 `.partial`，支援 HTTP Range 續傳，比對大小與 SHA-256 後才改名為正式檔；取消時刪除暫存，網路中斷則保留以便下次續傳。
- **設定檔**：先寫暫存檔，再以改名一次替換（atomic rename）。
- **sidecar 原始碼**：先解到暫存區並寫入 `.complete` 標記，最後才整個資料夾改名就位。
- **一鍵更新**：Windows 無法覆蓋執行中的程式，但可以改名——新版先下載到 `vopre.update.exe` 並驗證 SHA-256，再把執行中的程式改名為 `vopre.old.exe`、放入新版並重新啟動；第二步失敗時會把原檔放回。殘留檔在下次啟動時於背景清除。

### 🧹 會自己整理的資料夾
- **最久未用優先（LRU）的快取清理**：sidecar 每次使用一首歌時會更新它的 `.last_used` 時間；快取超過上限時從最久沒用的歌開始刪，且最近一首一律保留，避免剛處理完的歌馬上被刪。
- **舊環境自動回收**：更新後，舊版留下的 Python 環境與 sidecar 副本會先改名為 `.trash-*`，再於背景執行緒刪除，不拖慢啟動；仍被其他執行中版本使用的資料夾在 Windows 上無法改名，會自動略過、下次再試。
- **中斷殘留清除**：啟動時清掉上次中斷留下的暫存檔。

### 🌏 多語系的細節
- **依語言切換字型**：Windows 會依系統語言挑選 UI 字型，導致日文漢字被畫成中文字形（或反之）。Vopre 依介面語言改用 Microsoft JhengHei UI、Microsoft YaHei UI、Yu Gothic UI、Malgun Gothic 等字型，讓每種語言都顯示正確的字形。
- **自動化翻譯檢查**：測試會確認程式中用到的每一句文字在五種語言都存在、佔位符一致，且需要填值的文字都有傳入參數。
- **不重複的進度訊息**：每個處理階段準備了 50 句進度提示，長時間等待時不會一直看到同一句話。

### 🌐 對網路的克制
- **只在需要時連線**：模型隨用隨下；yt-dlp 每天最多檢查一次更新，失敗時一小時後才重試，離線時不會每次啟動都卡在等待逾時。
- **更新檢查不打擾**：檢查新版本在背景進行，失敗時靜默略過，不影響使用。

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

整體架構（Rust + nsh + Python sidecar，支援 Apple MPS）為跨平台設計，macOS 版打包與實測準備中。

---

## 開發方式

需求：[Rust](https://rustup.rs/)，以及在 Linux 上的 GTK 4 開發套件（4.14 以上）。Python、uv、FFmpeg 與 AI 模型都會下載到你選擇的資料夾（預設 `~\.vopre`，路徑記錄於 `vopre.toml`）。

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

![Vopre Banner](assets/banner.png)

[English](README.md) | **繁體中文**

# Vopre

簡易**人聲**分軌與**人聲** MIDI 輔助工具（獨立桌面應用程式）。協助音樂創作者與翻唱愛好者離線將歌曲拆分為**伴奏、主唱、和聲**，並將主唱與和聲轉換為 MIDI 及多種 DAW／歌聲合成器專案格式（`.dawproject`、`.rpp`、`.musicxml`、`.ustx`、`.svp`、`.vsqx`）。

**MIDI 只轉人聲**（主唱與和聲）。伴奏是一整軌音檔：不會再拆成鼓、貝斯等樂器，也不會產生樂器的 MIDI。

> ※ 本工具所有 AI 分軌與轉譜產出皆**僅供參考**，實際音高、節拍與和聲編排仍建議依個人聽感手動微調。

![Vopre 主畫面](docs/screenshot.zh-TW.png)

---

## 介面功能

- **三種介面語言**：繁體中文、English、日本語，右上角切換。
- **模型隨選安裝**：尚未安裝的選項會標示「需下載」，點選後確認大小即可下載，可取消、可重試。
- **桌面視窗**：雙擊即開，不需要瀏覽器；左欄放來源與匯出格式、中欄放分軌與 MIDI 設定、右欄看進度與結果。
- **兩種流程**：「新歌曲」（YouTube 連結或本機 WAV／FLAC／MP3）與「已處理的歌曲」（只重做 MIDI）。
- **三軌試聽**：處理完直接試聽伴奏、主唱、和聲（一次只播一軌），再下載 `.zip`。
- **安全取消**：按「取消處理」後，目前步驟做完就停止；已完成的分軌快取會保留。
- **淺色／深色主題**：右上角切換，下次啟動沿用（存在 `ui_settings.json`）。
- **智慧樂譜量化與選配歌詞對齊**：全域 DP 節拍階梯對齊、支援匯出含 10 ms 音高曲線與多聲部和聲的 `.ustx` / `.svp` / `.vsqx`，並提供輕量 ONNX 中／日文歌詞辨識與同音連唱切分。
- **跨顯卡加速**：NVIDIA CUDA 全速支援，另透過 Windows DirectML 支援 AMD Radeon / Intel Arc 加速所有 ONNX 模型。

---

## 快速開始

**AI 模型是在你自己的電腦上執行的。** 歌曲不用上傳、不限次數，但需要安裝的東西很大，網路慢時可能超過一小時。

| 版本 | 占用空間 | 安裝時需要的可用空間 | 處理 3 分鐘的歌 |
|---|---|---|---|
| **完整 NVIDIA 顯卡版 [A]**（支援 BS-RoFormer 最高精度，體積最大、較慢） | 約 8 GB | 14 GB | 約 1～2 分半 |
| **輕量全顯卡 DirectML 版 [C]**（免裝 CUDA，N 卡／AMD／Intel 皆可跑平衡／輕量 ONNX） | 約 3.5 GB | 6 GB | 約 1 分鐘 |
| **純 CPU 版 [B]**（不需顯卡，任何電腦都能跑；建議搭輕量模型） | 約 3 GB | 5 GB | 約 6 分鐘以上 |

以 RTX 4070 Ti 的電腦、快速版模型實測（高品質約 2 倍多），其他電腦會不同。RTX 50 系列尚未實測。

### 安裝精靈

到 [Releases](https://github.com/resin0000/Vopre/releases/latest) 下載 `Vopre_Setup.exe`，執行後選擇語言，照畫面操作。它會把 Python、AI 套件、FFmpeg 與基本模型下載到自己的資料夾並建立捷徑，不需要系統管理員權限（需要網路與數 GB 硬碟空間）。

要自己建置安裝檔，請先安裝 [Inno Setup](https://jrsoftware.org/isinfo.php) 6.4 以上，再執行 `powershell -ExecutionPolicy Bypass -File installer\build.ps1`，成品在 `installer\build\`。安裝檔沒有數位簽章，Windows 可能跳出藍色警告，按「其他資訊」→「仍要執行」。

### 更新

程式啟動時會向 GitHub 查詢有沒有新版本。有的話右上角會出現按鈕，按下去打開下載頁。程式不會自動下載或安裝任何東西。更新時執行新的安裝檔即可，語言、顯卡版或 CPU 版、安裝位置都會沿用。

### 從原始碼資料夾安裝

為了縮小專案體積，本專案不含 `venv\`、`models\` 大型權重與 `outputs\`。直接雙擊 **`scripts\安裝Vopre.bat`** 即可自動完成所有環境與模型建置：
1. 自動檢查並透過 `winget` 安裝 **Python 3.11** 與 **FFmpeg**。
2. 自動偵測是否有 NVIDIA 顯示卡，建立 `venv\` 並安裝對應版本的 PyTorch、ONNX Runtime 與全部相依套件。
3. 啟動互動式模型下載精靈（`setup_wizard.py`），一鍵選擇 **效能版（MDX + GAME Small，全套約 450 MB）** 或 **品質版（RoFormer + GAME Large，全套約 1.4 GB）**，也可自訂個別模型。
4. 完成後雙擊桌面的 **Vopre** 捷徑（或 `scripts\啟動Vopre.bat`），就像一般軟體一樣開啟視窗，不會出現終端機。啟動失敗時的訊息記在 `vopre.log`。

> 視窗使用系統的 Microsoft Edge WebView2（Windows 11 內建）。

<details>
<summary>手動安裝步驟（進階使用者）</summary>

### 1. 安裝基礎軟體
- **Python 3.11 (64-bit)**：https://www.python.org/downloads/release/python-3119/
  （安裝時請勾選 **Add python.exe to PATH**）
- **FFmpeg**（供 YouTube 下載與音訊轉檔）：
  - Windows 預編譯版（選 `ffmpeg-release-essentials.zip`）：https://www.gyan.dev/ffmpeg/builds/
  - 解壓後將 `ffmpeg.exe`、`ffprobe.exe` 所在路徑加入系統 `PATH`（或放入 `Vopre\ffmpeg\`）。

### 2. 建立虛擬環境並安裝套件
在 `Vopre\` 資料夾開啟 PowerShell：

```powershell
python -m venv venv
.\venv\Scripts\Activate.ps1
python -m pip install --upgrade pip

# PyTorch 與 ONNX Runtime（依顯卡二選一）
# 【A. 有 NVIDIA GPU（推薦）】
pip install torch==2.7.1 torchaudio==2.7.1 torchvision==0.22.1 --index-url https://download.pytorch.org/whl/cu128
pip install onnxruntime-gpu==1.24.4
# 【B. 純 CPU（非常慢，分離一首歌可能要數十分鐘）】
pip install torch torchaudio torchvision --index-url https://download.pytorch.org/whl/cpu
pip install onnxruntime

# 其餘套件
pip install -r requirements.txt

# 分軌與轉譜核心（加 --no-deps 避免 Windows 編譯 diffq 與拉入 tensorflow）
pip install --no-deps audio-separator basic-pitch

# 有 NVIDIA GPU 時：swift-f0 會帶入 CPU 版 onnxruntime，需換回 GPU 版
pip uninstall -y onnxruntime
pip install --force-reinstall --no-deps onnxruntime-gpu==1.24.4
```

</details>

### 3. 模型（全自動下載，也支援離線手動放置）

#### (1) 主唱轉 MIDI：GAME ONNX（可於介面自由切換 Small / Medium / Large）
- 介面上可直接選擇 **Small（~44 MB，輕量快速）**、**Medium（~171 MB，均衡推薦）** 或 **Large（~345 MB，最高精度）**；發行包若未預先附帶模型，首次執行時會**自動從官方 GitHub Releases 下載並解壓**至 `models\`（預設 Small，若有本機已安裝的模型則自動沿用）。
- 若需離線安裝，可至 https://github.com/openvpi/GAME/releases 手動下載對應壓縮檔並解壓至 `models\GAME-1.0.3-{small|medium|large}-onnx\`。

#### (2) 分離、去混響、拍點偵測（支援效能版／品質版切換，首次執行自動下載）
可於介面或安裝精靈選擇 **效能版（約 120 MB，輕量快速）** 或 **品質版（約 0.8 GB，頂規精度）**，首次處理歌曲時會自動下載到 `models\`：

| 用途 | 效能版（MDX，預設普及） | 品質版（RoFormer，最高精度） |
|---|---|---|
| 第一階段：全人聲／伴奏 | `Kim_Vocal_2.onnx` (~67 MB) | `model_bs_roformer_ep_317_sdr_12.9755.ckpt` (~610 MB) |
| 第二階段：主唱／和聲 | `UVR_MDXNET_KARA_2.onnx` (~53 MB) | `bs_roformer_karaoke_anvuew.ckpt` (~204 MB) |
| 去混響（只給主唱轉 MIDI 用） | `UVR-DeEcho-DeReverb.pth` (~213 MB) | 同左 |
| 拍點與小節偵測 | `beat_this-final0.ckpt` (~77 MB) | 同左 |

### 4. 啟動
雙擊 `scripts\啟動Vopre.bat`，或執行 `.\venv\Scripts\python.exe src\launcher.py` 開啟桌面視窗；改執行 `src/app.py` 則用瀏覽器開啟（除錯用）。

---

## 分軌品質怎麼選

| | 快速 | 高品質 |
|---|---|---|
| 3 分鐘的歌（顯卡版） | 約 1 分鐘 | 約 2 分半 |
| 模型大小 | 約 120 MB（安裝時附上） | 約 0.8 GB（第一次選用時下載） |
| 伴奏 | 好 | 差不多 |
| 主唱 | 有時混進和聲或雜音 | 比較乾淨 |
| 和聲 | 容易偏小聲、缺漏 | 明顯比較完整 |
| 適合 | 做伴奏、先試聽 | 扒和聲、用 MIDI 編曲 |

時間是在 RTX 4070 Ti 上實測；音質差異是用一首歌比較的結果，不同歌曲會不一樣。CPU 版跑高品質的時間沒有量過，會慢很多。

---

## 產出內容

每首歌輸出在 `outputs\<歌名>\`：

| 檔案 | 說明 |
|---|---|
| `01_Instrumental.wav`、`02_Main_Vocal.wav`、`03_Backing_Vocal.wav` | 伴奏、主唱、和聲分軌 |
| `04_Main_Vocal.mid` | 主唱 MIDI（只有人聲，沒有樂器） |
| `05_Backing_Vocal.mid` | 和聲 MIDI，每個聲部一軌（`Backing_Voice_1` 為最高聲部） |
| `06_Song_Info.txt` | 歌曲資訊 |
| `<歌名>.dawproject` / `.rpp` / `.ustx` / `.svp` / `.vsqx` / `07_Score_Melody.musicxml` | 依勾選的格式匯出（`.ustx` / `.svp` 含 F0 音高曲線與和聲軌） |
| `<歌名>_CoverPack.zip` | 以上全部打包 |

**第一小節對齊格線**：所有 WAV 與 MIDI 最前面都補了同樣長度的靜音（不超過一小節），讓歌曲的第一個強拍剛好落在小節線上。全部檔案從 0 秒開始擺放，DAW 的小節格線就會和音樂對齊。

**同名不同歌**：兩個來源不同但名稱相同的歌曲（例如兩個都叫 `audio.mp3` 的不同檔案），第二個會存成 `歌名_2`、第三個 `歌名_3`……

---

開發者可參考[系統架構](docs/ARCHITECTURE.zh-TW.md)。

## 授權與出處

Vopre 是開源軟體，採用 [GPL-3.0](LICENSE)。Copyright (C) 2026 resin0000。散布本程式或修改版時，必須以相同授權開源、保留 [NOTICE](NOTICE)，並標明出自 resin0000 與本儲存庫連結。

AI 模型與第三方套件依各自作者的條款，列在 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。請注意 GAME 模型權重限非商業使用（CC BY-NC-SA 4.0），部分分離模型作者未聲明授權。感謝 Ultimate Vocal Remover 與其開發者，以及所有模型作者。

### macOS

macOS 版**規劃中**，目前尚未提供。

## 使用範圍與免責聲明

1. **使用者責任**：請只處理你有權使用的歌曲；從 YouTube 下載須遵守 YouTube 的服務條款。未經授權發布他人音樂屬於侵權。
2. **準確性聲明**：AI 分軌與轉譜結果僅供參考，不保證完全精準或無誤差。
3. **著作權與責任自負**：本工具僅提供離線運算與格式轉換，不提供亦不儲存受版權保護之音樂內容。使用者應自行確保輸入來源合法；因使用本工具所衍生之版權爭議或任何直接、間接損失，概由使用者自行承擔。
4. **現況提供（AS-IS）**：本軟體以現況提供，不附帶任何明示或默示擔保；第三方開源元件（如 FFmpeg、PyTorch 等）之授權條款歸屬於各原開發團隊。

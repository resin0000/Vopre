# EasyCover 開發與更新日誌（Changelog）

本文件記錄 EasyCover（原開發代號 CoverStudio）從初代原型到正式開源上 Git 的完整演進歷程、模型選型實驗與架構調整。

---

## [v2.0.0] - 2026-12-27｜全新介面，支援 macOS

與 1.0.2 相比的變更。

### ⚠️ 升級前請先看
- **第一次啟動會重建一次 Python 環境**，因為套件清單有變動；舊環境會自動刪除。
- **「平衡」需要一個新模型**（約 204 MB）。只裝了 1.0.2 模型的人，第一次啟動會看到選擇品質的畫面。用「平衡」重新分離舊歌時不會沿用舊的分軌；只重做 MIDI 則不受影響。
- **設定檔換了位置**：設定與資料夾位置合併成一個 `vopre.toml`，Windows 在 `%APPDATA%\Vopre`。舊設定會自動帶過來，原本的檔案不會更動。`vopre.exe` 旁邊若有 `vopre.toml`，則優先使用那一份。
- Windows 需要 10（1809 版）以上。

### ✨ 全新介面
- 整個介面改用 nsh 重寫：側邊欄分成**分離音軌**、**伴奏音檔 (MMO)**、**歌曲**、**模型**與**設定**。
- 每一頁底部都有同一條工作列：開始、查看進度、開啟結果。
- 歌曲來源只剩一個輸入框，可以貼連結、選檔案，或直接把音檔拖進視窗。
- 模型直接在表單裡選，品質多了「自訂」一項，可存成預設集。
- 外觀可跟隨系統的淺色／深色。

### 🎵 歌曲
- **「歌曲」頁面**：列出處理過的歌，可搜尋、試聽、查看資訊、刪除，或重做 MIDI 與歌詞。
- **試聽播放器**：顯示波形，可切換原曲與各分軌，支援鍵盤操作。
- **速度修正**：BPM 偵測成一半或兩倍時，可用 ×2 或 ÷2 重做，Vopre 會記住這首歌的正確速度。
- **保留影片**（選用）：YouTube 來源可另存一份與分軌對齊的無聲影片。

### 🎚️ 分軌、MIDI 與歌詞
- 「平衡」的主唱／和聲模型改為 anvuew BS-RoFormer Karaoke。
- 專案檔裡的 MIDI 軌有名稱，並鎖定在時間上，更改專案速度時不會跑掉。
- 修正日文歌詞中數字讀音影響對齊的問題。

### 🛡️ 更可靠
- 處理或下載途中要關閉、取消或重新啟動時，會先詢問。
- 模型下載會排隊進行；取消與失敗會分開顯示。
- 開始前先檢查磁碟空間；下載與處理失敗時改用看得懂的說明。
- 貼上播放清單連結時會直接說明不支援；連結同時帶有影片與清單時，只處理那支影片。
- 同一時間只會執行一個 Vopre，再次開啟會切換到原本的視窗。
- 在背景處理時，工作結束會閃爍工作列圖示。

### 🍎 macOS
- 首次提供 macOS 版（`.dmg`），需要 macOS 14 以上與 Apple Silicon。尚未經過 Apple 公證，第一次開啟請到「系統設定 → 隱私權與安全性」按「強制打開」。
- macOS 版無法在 App 內更新，請下載新的 `.dmg`。

---

## [v1.0.0] - 2026-12-17｜首次公開版本

以下內容皆包含在 1.0.0；再往下的舊版號是公開前的開發紀錄。

### ✨ 改名
- 專案改名為 **Vopre**（原 EasyCover），新圖示、啟動畫面與橫幅。已安裝的版本直接執行新安裝檔即可升級。

### 🎚️ 分軌與 MIDI
- 品質版的主唱／和聲模型改為 anvuew BS-RoFormer Karaoke（約 204 MB，原 871 MB）。
- 和聲轉 MIDI 前不再去混響。
- 修正全新安裝缺少 `ml_collections`，導致品質版無法使用。

### 🪟 安裝與介面
- 安裝時偵測並沿用電腦上的 Python 3.11、FFmpeg；下載模型前沿用 Ultimate Vocal Remover 裡相同的檔案。
- 介面與說明文件標明 MIDI 只轉人聲；分軌品質附一行差異說明。
- 處理中畫面：文案框固定高度、顯示已經過時間；處理中也能切換語言。
- 英、日文進度文案補到每階段 50 句。
- 硬體狀態改為清楚標示 CPU 版。
- 安裝中可按「取消」，重跑安裝檔接續。
- 安裝錯誤訊息支援三語。
- 點版本號可看作者、授權與模型出處。

### 📄 授權
- 採用 GPL-3.0，附 `NOTICE`（須標明出處）與 `THIRD_PARTY_NOTICES.md`。
- macOS 版改列為規劃中。

### 🔔 更新通知
- 啟動時檢查 GitHub Releases，有新版在右上角提示並開啟下載頁；不自動下載或執行。
- 重跑安裝檔沿用語言、版本類型與安裝位置。
- FFmpeg 改從固定版本的 GitHub 鏡像下載（原網站常回 503）。

### 介面改版：Gradio → NiceGUI 桌面視窗

### ✨ 新功能
- **三欄式桌面工作站（`app.py`、`launcher.py`、`assets/ui_theme.css`、`templates/header.html`）**：Glassmorphism 藍橘設計，淺色／深色可切換並記住選擇。
- **三軌試聽播放器**：處理完成後直接試聽伴奏、主唱、和聲，一次只播一軌。
- **安全取消**：在步驟之間停止，不產生素材包，已完成的分軌快取保留。
- **結果摘要卡**：BPM、調性、前置空白、和聲聲部一眼看完。

### 📦 模型隨選安裝與資料夾整理
- 尚未安裝的品質選項顯示「需下載」，在主程式內確認後下載，含進度、取消與重試（`src/model_download.py`）。
- 所有 Python 原始碼移到 `src/`。

### 📦 安裝版本自選
- 安裝精靈可選顯卡版或 CPU 版（不預選），重跑安裝檔即可切換；顯卡版一律使用 CUDA 12.8（支援 RTX 50，尚未實機測試）。
- 下載暫存放在安裝資料夾、裝完刪除；裝完檢查顯卡是否真的可用。
- 實測（RTX 4070 Ti，3 分鐘音檔）：顯卡版 49 秒、CPU 版 372 秒；占用 8.2 GB／2.9 GB。

### 💅 介面手感
- 字重加重；按鈕與選項卡有按壓回彈；分頁切換有滑動淡入，卡片高度不再跳動。
- 啟動畫面改為玻璃質感，淺色／深色跟著主題。
- 匯出格式預設不勾（仍輸出分軌音檔與 MIDI）。
- 下載提示的兩顆按鈕同大小；「需下載」固定在選項卡底部。

### 🌐 三種語言與安裝精靈
- 介面支援繁體中文、English、日本語，右上角切換（`src/i18n.py`，選擇存在 `language.txt`）；處理摘要與 `06_Song_Info.txt` 跟著目前語言。
- Windows 安裝精靈（`installer/`，Inno Setup）：安裝時選語言，自動下載執行環境、套件與基本模型，附解除安裝。
- 從原始碼安裝用的腳本移到 `scripts/`。
- README 改為英文版，另附 `README.zh-TW.md`，移除流程圖。

### 🔧 調整
- 移除和聲導覽頁（`06_Harmony_Guide.html`、上網搜尋歌詞、`syncedlyrics` 相依套件）；和聲 MIDI 拆軌不受影響。
- 相依套件以 `nicegui>=3.0.0` 取代 `gradio`；舊使用者重跑安裝精靈即可升級。
- `啟動EasyCover.bat` 改為開啟桌面視窗（`launcher.py`），異常結束時才停住顯示訊息。
- `progress_messages.py` 改用純回呼回報進度，不再依賴介面框架。
- 連接埠 7860 被占用時自動改用下一個可用埠。
- Windows 啟動不再出現終端機視窗：安裝精靈建立桌面捷徑、啟動時顯示等待畫面、同時只開一個視窗，訊息寫入 `easycover.log`。
- 移除硬體設定區塊：自動偵測 GPU；GPU 上限固定 80%、CPU 上限 60%（`runtime_env.py`）。
- 介面文字精簡，不再顯示模型名稱與容量；匯出格式移到主按鈕上方；三欄卡片等高。

### 🐛 修正
- 有 NVIDIA 顯卡時，乾淨安裝後 ONNX Runtime 只用 CPU（`swift-f0` 帶入的 CPU 版蓋掉 GPU 版）。兩個安裝腳本現在裝完會換回 GPU 版並固定為 1.24.4。
- 重新產生 `icon.png` 與 `favicon.ico`：舊的 `icon.png` 只有白色方塊，`favicon.ico` 最大僅 48px，視窗與工作列圖示模糊。現在由 `icon.svg` 輸出 16～256px，鏤空處墊白以便在深色工作列辨識。

---

## 公開前的開發紀錄

首次公開版本之前的內部紀錄。

<details>
<summary>展開</summary>

### 開發紀錄｜2026-12-16｜效能版（MDX）／品質版（RoFormer）雙方案＋和聲拆軌與去雜音升級

### ✨ 功能與演算法升級
- **分軌模型支援「效能版 MDX」與「品質版 RoFormer」切換（`config.py`、`audio_sep.py`、`app.py`、`setup_wizard.py`）**
  - 重新加入輕量高效的 MDX 模型組合（`Kim_Vocal_2.onnx` + `UVR_MDXNET_KARA_2.onnx`，共約 **120 MB**），與頂規 RoFormer（約 1.48 GB）並列於介面「新歌曲」分頁自由切換，快取會自動依方案區隔。
  - 安裝精靈（`setup_wizard.py`）首頁直接提供 **效能版（MDX + GAME Small，全套約 450 MB）** 與 **品質版（RoFormer + GAME Large，全套約 2.1 GB）** 一鍵安裝（亦保留自訂挑選），大幅降低下載門檻與硬體需求。
- **和聲自動拆軌與去雜音升級（`midi_transcribe.py`、`app.py`）**
  - **修復空軌成本為 0 造成的單聲部跳軌 Bug**：加入空軌啟動成本、靜音時間指數衰減（`DECAY_TAU_SEC=1.8s`）與自然音域中心（高／中／低）錨點。
  - **保留 L/R 立體聲擺位參與拆軌**：計算每顆和聲音符的人聲頻段左右擺位，拆軌時納入同聲道連續性，減少左右和聲互換跳軌。
  - **過濾強化**：新增 ±1 半音抖音殘影過濾、下方次諧波（-12 半音）過濾、±1 半音主唱滑音漏音過濾，以及調性輔助過濾（剔除調外且極弱短雜音，保留真實轉調與經過音）。
  - **實測成效**（3 首實曲同源和聲對照）：《Magia》單聲部跳軌率 **31.6% → 13.5%**、±1 半音衝突 **76 → 3**；《BADDY BADDY》跳軌率 **50.0% → 29.2%**、調外雜音 **16.4% → 8.9%**；《A Song Of Romance》±1 半音衝突 **12 → 0**、調外雜音 **8.9% → 3.6%**。

---

### 開發紀錄｜2026-12-16｜一鍵安裝精靈與主唱轉譜模型大／中／小體量可選

### ✨ 功能升級
- **一鍵安裝精靈與互動式模型下載器（`安裝EasyCover.bat`、`setup_wizard.py`）**
  - 雙擊 `安裝EasyCover.bat` 即可自動透過 `winget` 補裝 Python 3.11 與 FFmpeg、偵測 NVIDIA 顯卡、建立 `venv` 並裝好全部套件。
  - 內建跨平台 `setup_wizard.py`，引導使用者選擇預先下載 GAME Small／Medium／Large 以及核心分離／去混響／拍點模型，開箱即用。
- **GAME ONNX 大／中／小體量選擇與自動下載（`game_engine.py`、`midi_transcribe.py`、`app.py`）**
  - 介面「MIDI 與匯出設定」新增 **Small（約 44 MB）／Medium（約 171 MB）／Large（約 345 MB）** 單選切換，方便發行包內附輕量 `Small` 模型或零預載分享。
  - 若選擇的體量尚未下載，首次推論時自動從 OpenVPI 官方 GitHub Releases 串流下載並安全解壓至 `models/`；啟動時若本機已有任一版本則優先沿用，否則預設 `Small`。

---

### 開發紀錄｜2026-12-16｜品牌視覺定案：Right-Stretched Pill Icon 與 Swiss / Bauhaus 雙版 Banner

### 🎨 視覺識別與介面實裝
- **品牌 Icon 定案（`assets/icon.svg`、`assets/icon.png`、`assets/favicon.ico`）**
  - 採用右側出血實心半橢圓搭配右移膠囊負空間（Right-Stretched Pill），並於工作區介面提供透明鏤空版，與暖米色底板自然融合；同步匯出 16/32/48px `favicon.ico` 與 512px PNG。
- **工作區頂部橫幅實裝（`app.py`、`launcher.py`、`templates/harmony_guide.html`）**
  - 將 `app.py` 頂部標題升級為 **Swiss Hardware** 風格橫條，整合透明鏤空 Icon、硬體加速狀態指示燈與三軌（伴奏／主唱 + MIDI／和聲）視覺儀表。
  - `app.py` 與 `launcher.py` 啟用 `favicon_path`；`templates/harmony_guide.html` 內嵌 SVG Favicon。
- **GitHub 主視覺 Banner（`assets/banner.png`、`README.md`）**
  - 採用 **Bauhaus Split-Poster** 四宮格幾何風格（`1600×720`），結合定案 Icon 與 `BS-RoFormer × GAME MIDI` 技術標示，置頂於 `README.md`。

---

### 開發紀錄｜2026-12-16｜架構精簡、BPM 格線重寫、轉譜升級、進度輪播與 GitHub 上線

### ✨ 核心演算法與功能升級
- **拍點與固定 BPM 格線重寫（`beat_grid.py`）**
  - 導入 `beat_this` 模型（`beat_this-final0.ckpt`）取代舊版 `librosa` 整數 BPM 偵測，並移除容易誤查不同版本的網路查 BPM 功能；優先順序改為「手動輸入（支援小數）＞本機偵測」。
  - 修正半速／倍速段落混算導致 BPM 失真的問題，改採全域候選 BPM 格線掃描（精確至小數點後兩位）。
  - 實測 5 首歌曲拍點對齊率由 15–31% 提升至 **64–96%**（例：《A Song Of Romance》235.99 BPM、《The Whole Blue World》200.00 BPM、《Paranatellon》174.00 BPM）。
  - 新增「第一小節前置對齊空白」：所有輸出 WAV 與 MIDI 前端補齊相同長度靜音（原始分軌保留於 `.cache\` 避免重複累加），拖入任何 DAW 從 0 秒對齊即可貼合小節線。
  - 新增格線吻合度檢查，遇變速曲（如《Bohemian Rhapsody》、《Odd Dice》）自動標註「速度不固定，格線只能大致對齊」。
- **主唱轉 MIDI 後處理與調性輔助升級（`vocal_postproc.py`、`music_key.py`、`audio_sep.py`）**
  - 新增 **1～4 半音雙 F0 共識修正**：`SwiftF0` 與 `TorchFCPE` 高度一致時，自動拉回 GAME 的非八度偏移。
  - 加入 `librosa.estimate_tuning()` 音準基準校正；轉主唱 MIDI 時在 `.5` 半音邊界優先吸附伴奏調內音，完成後再結合主唱音符二次確認調性。
  - 新增短音有聲率過濾與氣息頭尾修剪（剔除 Rap 爆破音／無聲子音碎片並縮短尾音拖尾）。
  - 改良同音連唱 RMS 谷底切分（限制最小切分間距 100ms、過短碎片併回相鄰音符不留空洞），並新增選用「主唱節奏對齊強度」滑桿（預設 0 關閉）。
- **和聲轉 MIDI 與聲部拆分升級（`midi_transcribe.py`）**
  - 回歸並升級「**自動偵測和聲聲部數**」（預設開啟，取消可手動指定 0～4 軌）：整合時間排序泛音假音過濾、忽略 `< 60ms` 換字重疊、分段估計聲部數，並改以去混響和聲軌相對主唱軌量測左右聲道寬度。
  - 重寫聲部追蹤與分配演算法（固定 `Voice_1` 為最高聲部、不截斷前音、濾除主唱漏音），聲部一致性從 51–54% 提升至 **97–98%**。
  - 人聲前處理改為 **99.5 百分位穩健正規化＋tanh 柔性壓限**（上限 0.95，取代硬削峰，避免降取樣至 16 kHz 時破音與產生假泛音）。
  - 實作**立體聲 L/R 分開辨識＋重疊去重合併**（僅於 `Side/Mid >= 0.15` 時觸發，單聲道不重複計算），並將 Basic Pitch 門檻調校為 `onset=0.38 / frame=0.25`：
    - 合成和聲基準抓到率：**52.5% → 64.4%**（F1：**65.6 → 70.4**）。
    - 真實歌曲和聲有聲覆蓋率：《A Song Of Romance》**91.8% → 99.9%**、《Bohemian Rhapsody》**64.8% → 88.0%**。
- **MusicXML 樂譜匯出升級（`musicxml_export.py`）**
  - 整合 `music21`，支援 1/16 拍量化、跨小節自動連結線、調號與對應升降記號。
- **快取、系統穩定性與介面體驗（`song_cache.py`、`config.py`、`progress_messages.py`、`app.py`）**
  - 集中管理每首歌的 `.cache\` 與 `meta.json`，加入 `TEMPO_ANALYSIS_VERSION` 與 `SEP_QUALITY_NAME` 檢核，演算法或分離模型改版時自動重算。
  - 支援依 YouTube 影片 ID／檔案內容雜湊辨識來源，同名不同歌自動流水編號（`歌名_2`、`歌名_3`），命中快取時不再重抓 YouTube 音檔。
  - 修正 GPU 限速改為推論當下動態讀取滑桿上限（快取中的 GAME／FCPE 皆即時生效），「開始處理」與「只重做 MIDI」共用單一排隊名額避免搶顯卡。
  - 確保 `runtime_env.py` 於最先載入使 CPU 執行緒上限生效；完整錯誤堆疊自動寫入 `outputs/error_log.txt`。
  - **新增進度條俏皮文案、3 秒輪播與完成提示音（`progress_messages.py`、`audio_sep.py`）**：為 11 個處理階段各設計 50 句（共 550 句）不含模型名、檔名與硬體加速字眼的俏皮台詞（移除分離階段進度條的硬體加速狀態後綴），進入階段時隨機顯示、停留超過 3 秒自動於背景不重複輪播；素材包 `.zip` 產出完成時透過本機音訊播放柔和和弦提示音，切窗或最小化也能收到通知。

### 🔬 模型選型實驗與取捨紀錄
- **第二階段 Karaoke 分離模型融合實驗（放棄融合，維持單一 `aufr33`）**
  - 測試將 `aufr33`、`gabox_v2`、`becruily` 三模型平均融合。
  - 以已知正確答案的同節奏合成和聲測試（SDR 越高越好）：`gabox_v2` 與 `becruily` 會將同節奏和聲留在主唱軌（和聲 SDR 約 0 dB），導致三模型融合反而比單一 `aufr33` 低 3–6 dB，且每首歌多耗時約 1.5 分鐘。確認維持單一 `aufr33`。
- **和聲多音轉譜模型調研與實測（保留並調校 Basic Pitch）**
  - **YourMT3+**：定位偏「未分離整曲多樂器轉譜」（權重約 536 MB、自迴歸較慢、程式碼採 GPL-3.0 授權），不適合本專案純和聲流程，未採用。
  - **M0TET**（19M 參數，專攻多聲部合唱）：實際安裝於 GPU 跑分測試，在「流行歌同歌手疊錄＋AI 分離」情境下受音色重疊影響，F1（59.7–60.8）與真實歌曲覆蓋率皆低於調校版 Basic Pitch（F1 70.4–71.3），且權重為 CC BY-NC 4.0 非商用授權，故不採用。

### 🧹 重構、清理與開源整備
- **專案模組化與模板分離**
  - 將原本 1,800+ 行的 `app.py` 拆分為職責明確的獨立模組，移除內嵌 CSS／JS／HTML 自訂外觀程式碼、回歸預設 Gradio 介面，並將和聲導覽頁抽離為獨立的 `templates/harmony_guide.html`。
- **徹底移除變速表、自動換拍號與輕量化模式**
  - 舊版自動換拍號容易產生逐小節速度抖動與假速度，刪除 `tempo_map.py` 與 `tempo_export_formats.py`。
  - 拆分為精簡的固定 4/4 拍匯出模組：`dawproject_export.py`、`reaper_export.py`、`musicxml_export.py`、`pack_export.py`。
  - 移除輕量化分離模式與冗餘的「MIDI 速度跟隨歌曲 BPM」選項，統一走高音質 RoFormer 流程。
- **清理冗餘模型與舊產出**
  - 移除未用模型：`gabox_v2`、`becruily`、`Kim_Vocal_2.onnx`、`UVR_MDXNET_KARA_2.onnx` 與測試用 `m0tet` 套件（`models\` 精簡為 5 個核心模型）。
  - 清除舊版產出 `07_Tempo_Map.mid` 與 `.midi_cache\`。
- **專案整併與 GitHub 上線**
  - 定名為 `EasyCover`，推送至 GitHub（`resin0000/EasyCover`），建立完整 `.gitignore`（排除 `venv/`、`models/`、`outputs/` 與權重檔）並更新 `README.md` 與 `requirements.txt`。
  - 將本機 `models\`、`outputs\`、`venv\` 整合回 `D:\EasyCover` 單一開發目錄，便於多人分支協作。

---

### 開發紀錄｜2026-12-15｜第二階段分離升級與系統控管

- **第二階段主唱／和聲分離升級**：由舊版 MDX（`UVR_MDXNET_KARA_2.onnx`）升級為 **Mel-RoFormer Karaoke (`aufr33_viperx`, SDR 10.19)**，顯著減少主唱與和聲互相殘留。
- **硬體資源與執行體驗最佳化**：
  - 實作 GPU 佔空比限速機制（`config.py` `gpu_throttle`，透過 PyTorch forward hook 與 ONNX session 包裝動態控制）。
  - 加入 `runtime_env.py` 限制 CPU 執行緒上限，避免背景運算卡死系統。
  - 透過 `launcher.py` 支援 `pywebview` 桌面獨立視窗啟動。

---

### 開發紀錄｜2026-12-13｜核心 AI 模型全面升級（RoFormer + GAME + 雙 F0 校準）

- **第一階段分離升級**：由舊版 MDX（`Kim_Vocal_2.onnx`）升級為 **BS-RoFormer (`ep_317`, SDR 12.97)**，大幅提升全人聲與伴奏分離品質。
- **加入去混響前處理**：導入 **UVR-DeEcho-DeReverb**，獨立產出乾聲版本供轉 MIDI 引擎使用，同時保留原分軌自然空間感。
- **主唱轉 MIDI 升級**：
  - 導入 OpenVPI **GAME-1.0.3-large (ONNX)**（`game_engine.py`）負責歌聲節點切分與音高估計。
  - 建立 `vocal_postproc.py` 後處理管線：整合 **TorchFCPE + SwiftF0** 雙 F0 交叉驗證、漢恩窗加權中位數與八度誤判防誤殺。
- **匯出與輔助功能擴充**：
  - 加入調性偵測（`music_key.py`）、歌詞搜尋與逐句和聲擺位導覽頁（`lyrics_harmony.py`、`06_Harmony_Guide.html`）。
  - 支援 `.dawproject`、`.rpp`、`.musicxml` 多格式匯出與 `_CoverPack.zip` 一鍵打包。
  - （早期實驗）嘗試 `librosa` 拍點與變速／自動換拍號匯出（已於 v1.0.0 重寫移除）。

---

### 開發紀錄｜2026-12-04｜初代原型建立（CoverStudio）

- 建立專案基礎架構與 Gradio Web 操作介面（`app.py`），支援 YouTube 連結（`yt-dlp`）與本機音檔輸入。
- 建立初代兩階段離線人聲分離流程（MDX `Kim_Vocal_2.onnx` + `UVR_MDXNET_KARA_2.onnx`），輸出伴奏、主唱、和聲三軌 WAV。
- 整合 Spotify **Basic Pitch** 進行人聲轉 MIDI，完成「音訊輸入 → 分軌 → MIDI 輸出」端到端流程。

</details>

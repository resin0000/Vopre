# 系統架構

### 目錄與模組職責
```text
Vopre\
├── assets\               # 圖示、橫幅與介面樣式 (ui_theme.css)
├── src\                  # 程式原始碼
│   ├── app.py                # 主程式：NiceGUI 介面與處理流程協調
│   ├── progress_messages.py  # 進度條俏皮文案與背景定時輪播
│   ├── runtime_env.py        # CPU 執行緒上限（必須最先載入）
│   ├── config.py             # 路徑、模型常數、運算裝置選擇與 GPU 限速
│   ├── device_utils.py       # DXGI 顯示卡列舉與 CUDA / DirectML / CPU 提供者選擇
│   ├── song_cache.py         # 每首歌的資料夾配置、meta.json 快取、流水編號、舊版資料夾相容
│   ├── audio_sep.py          # 來源識別與下載、兩階段分離、去混響、伴奏色度
│   ├── beat_grid.py          # 拍點偵測（beat_this）、固定 BPM 擬合、第一小節對齊用的前置空白
│   ├── music_key.py          # 調性判斷（KeyInfo：調名、調內音、調號）
│   ├── midi_transcribe.py    # 主唱（GAME）與和聲（Basic Pitch）轉 MIDI、和聲聲部估計與拆軌
│   ├── vocal_postproc.py     # 主唱轉譜後處理（雙 F0 共識、調內音吸附、氣息修剪、同音連唱切分、節奏對齊）
│   ├── smart_quantize.py     # 智慧樂譜節奏量化（DP 節拍階梯對齊與自動細分）
│   ├── game_engine.py        # GAME ONNX 模型批次推論與 5–15 秒切片封裝
│   ├── lyric_mapping.py      # GAME-first 單調 DP 歌詞對齊與母音核切分（選配）
│   ├── lyric_pipeline.py     # 輕量 ONNX 歌詞辨識與 TiFA 強制對齊管線（選配）
│   ├── lyric_vendor\         # 內建的輕量 ONNX 歌詞推論與字典模組（Apache-2.0）
│   ├── pack_export.py        # BPM 決定、各格式匯出、Song Info、ZIP 打包與結果摘要
│   ├── dawproject_export.py  # .dawproject 匯出
│   ├── reaper_export.py      # REAPER .rpp 匯出
│   ├── musicxml_export.py    # MusicXML 主旋律樂譜匯出（music21）
│   ├── synth_export.py       # OpenUtau .ustx / Synthesizer V .svp / Vocaloid .vsqx 匯出（含 F0 音高曲線）
│   ├── templates\            # 介面標頭 HTML 模板
│   ├── launcher.py           # 桌面視窗入口（啟動腳本執行的就是它）
│   └── setup_wizard.py       # 互動式模型下載精靈（GAME 大中小與核心模型）
├── requirements.txt
├── scripts\             # 從原始碼安裝與啟動用
│   ├── 安裝Vopre.bat     # Windows 一鍵安裝精靈入口（呼叫 install_windows.ps1）
│   ├── install_windows.ps1   # Windows 安裝精靈腳本
│   └── 啟動Vopre.bat
├── models\               # AI 模型權重
└── outputs\              # 處理結果與快取（每首歌的 .cache\ 存原始分軌與分析結果）
```

### 關鍵設計
- **固定 BPM、4/4 拍**：BPM 由所有拍點線性回歸而來（精確到小數點兩位）；手動輸入優先。
- **快取**：分離結果、去混響結果與拍點／調性分析都存在 `.cache\`，「只重做 MIDI」不必重新分離。分離設定改變（`config.SEP_QUALITY_NAME`）時舊快取自動失效。
- **資源上限**：有 GPU 就用 GPU，沒有則用 CPU；GPU 上限固定 80%、CPU 上限 60%（限制可用核心）。
- **一次一條流程**：「開始處理」與「只重做 MIDI」共用排隊名額，不會同時搶 GPU。
- **錯誤紀錄**：完整錯誤寫在 `outputs\error_log.txt`。

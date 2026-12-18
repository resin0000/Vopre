"""
介面語言（繁體中文／English／日本語）。

程式裡一律寫繁體中文原文，顯示前用 tr() 換成目前語言；查不到的字串原樣顯示。
語言存在專案資料夾的 language.txt：安裝精靈依選擇寫入，介面右上角切換也寫同一個檔。
沒有這個檔時依 Windows／系統語系決定。
"""
import locale
import os
import sys

LANGUAGES = {"zhtw": "繁體中文", "en": "English", "ja": "日本語"}
_FILE = "language.txt"
_current = None


def _system_language():
    try:
        if sys.platform == "win32":
            import ctypes

            code = locale.windows_locale.get(ctypes.windll.kernel32.GetUserDefaultUILanguage(), "")
        else:
            code = os.environ.get("LANG") or locale.getlocale()[0] or ""
    except Exception:
        return "zhtw"
    if code.startswith("zh"):
        return "zhtw"
    return "ja" if code.startswith("ja") else "en"


def language():
    """目前語言代碼。第一次呼叫時從工作目錄讀取（啟動器已切到專案資料夾）。"""
    global _current
    if _current is None:
        try:
            with open(_FILE, encoding="utf-8-sig") as f:
                saved = f.read().strip()
        except OSError:
            saved = ""
        _current = saved if saved in LANGUAGES else _system_language()
    return _current


def set_language(code):
    global _current
    if code not in LANGUAGES:
        return
    _current = code
    try:
        with open(_FILE, "w", encoding="utf-8") as f:
            f.write(code)
    except OSError:
        pass


def tr(text, **values):
    """把繁體中文原文換成目前語言；values 代入 {名稱} 佔位。"""
    code = language()
    if code != "zhtw" and text in _TEXT:
        text = _TEXT[text][0 if code == "en" else 1]
    return text.format(**values) if values else text


# 原文: (English, 日本語)
_TEXT = {
    # 標頭與版面
    "翻唱製作用人聲分軌與人聲 MIDI 工作站": ("Vocal stem and vocal MIDI workstation for cover songs", "カバー制作向けボーカル分離＆ボーカルMIDIワークステーション"),
    "人聲分軌與人聲 MIDI（不含樂器分軌；產出僅供參考）": ("Vocal stems and vocal MIDI; no per-instrument stems (for reference only)", "ボーカル分離とボーカルMIDI（楽器別の分離はなし・結果は参考用）"),
    "硬體狀態：": ("Hardware: ", "ハードウェア："),
    "GPU 加速中 ({name})": ("GPU acceleration ({name})", "GPU 使用中（{name}）"),
    "DirectML 加速中 ({name})": ("DirectML acceleration ({name})", "DirectML 使用中（{name}）"),
    "CPU 版（3 分鐘的歌約需 6 分鐘以上）": ("CPU version (a 3-minute song takes 6+ min)", "CPU 版（3分の曲で6分以上）"),
    "偵測不到顯示卡，改用 CPU（請更新 NVIDIA 驅動程式）": ("No graphics card detected, using CPU (update your NVIDIA driver)", "GPU が見つからないため CPU を使用（NVIDIA ドライバーを更新してください）"),
    "已經過 {time}": ("Elapsed {time}", "経過 {time}"),
    "有新版本 v{version}": ("New version v{version}", "新しいバージョン v{version}"),
    "作者：resin0000": ("Author: resin0000", "作者：resin0000"),
    "開源軟體，採用 GPL-3.0 授權。": ("Open source under the GPL-3.0 licence.", "GPL-3.0 ライセンスのオープンソースです。"),
    "AI 模型與第三方元件依各自作者的條款。": ("AI models and third-party components keep their authors' terms.", "AI モデルと外部コンポーネントは各作者の条件に従います。"),
    "原始碼": ("Source code", "ソースコード"),
    "模型與第三方元件": ("Models and third-party components", "モデルと外部コンポーネント"),
    "關閉": ("Close", "閉じる"),
    "關於 Vopre": ("About Vopre", "Vopre について"),
    "深色模式": ("Dark mode", "ダークモード"),
    "淺色模式": ("Light mode", "ライトモード"),
    "伴奏軌 Instrumental": ("Instrumental", "伴奏 Instrumental"),
    "主唱 + MIDI": ("Lead vocal + MIDI", "メインボーカル + MIDI"),
    "和聲聲部 Harmony": ("Harmony parts", "ハモリ Harmony"),
    "主唱軌 Main Vocal": ("Lead vocal", "メインボーカル Main Vocal"),
    "和聲軌 Harmony": ("Harmony", "ハモリ Harmony"),
    # 左欄
    "新歌曲": ("New song", "新しい曲"),
    "已處理的歌曲": ("Processed songs", "処理済みの曲"),
    "YouTube 連結": ("YouTube link", "YouTube のリンク"),
    "或上傳本機音檔（WAV / FLAC / MP3）": ("Or upload an audio file (WAV / FLAC / MP3)", "または音声ファイルをアップロード（WAV / FLAC / MP3）"),
    "拖放或點擊選擇音檔": ("Drop a file or click to choose", "ドラッグ＆ドロップまたはクリックで選択"),
    "尚未選擇本機音檔": ("No file selected", "ファイルが選択されていません"),
    "已選取：{name}": ("Selected: {name}", "選択中：{name}"),
    "移除": ("Remove", "削除"),
    "沿用上次的分軌": ("Reuse previous stems", "前回の分離結果を使う"),
    "選擇曲目": ("Choose a song", "曲を選択"),
    "重新整理": ("Refresh", "更新"),
    "不重新分軌，只重做 MIDI": ("Keeps the stems and redoes only the MIDI", "分離はそのまま、MIDI だけ作り直します"),
    "匯出格式": ("Export formats", "書き出し形式"),
    "不勾選也可以：仍會輸出分軌音檔與 MIDI": ("Optional: stems and MIDI are always exported", "選ばなくてもOK：ステムと MIDI は常に書き出されます"),
    "處理中…": ("Processing…", "処理中…"),
    "處理完成": ("Done", "完了しました"),
    "REAPER 專案檔 (.rpp)": ("REAPER project (.rpp)", "REAPER プロジェクト (.rpp)"),
    "MusicXML 樂譜 (.musicxml)": ("MusicXML score (.musicxml)", "MusicXML 楽譜 (.musicxml)"),
    "OpenUtau 專案檔 (.ustx)": ("OpenUtau project (.ustx)", "OpenUtau プロジェクト (.ustx)"),
    "Synthesizer V 專案檔 (.svp)": ("Synthesizer V project (.svp)", "Synthesizer V プロジェクト (.svp)"),
    "Vocaloid 專案檔 (.vsqx)": ("Vocaloid project (.vsqx)", "Vocaloid プロジェクト (.vsqx)"),
    "開始處理": ("Start", "処理を開始"),
    "只重做 MIDI": ("Redo MIDI only", "MIDI だけ作り直す"),
    # 中欄
    "分軌品質": ("Separation quality", "分離の品質"),
    "處理品質": ("Quality preset", "品質プラン"),
    "快速": ("Fast", "高速"),
    "輕量": ("Fast", "軽量"),
    "平衡": ("Balanced", "バランス"),
    "高品質": ("High quality", "高品質"),
    "最高精度": ("Best quality", "最高精度"),
    "需下載": ("Download", "要ダウンロード"),
    "人聲 MIDI 設定": ("Vocal MIDI settings", "ボーカル MIDI 設定"),
    "BS-RoFormer + GAME Large（約 1.1 GB）；和聲與轉譜精度最高，速度較慢且分軌加速僅限 NVIDIA。": (
        "BS-RoFormer + GAME Large (~1.1 GB); best harmony & MIDI accuracy, slower, and separation GPU acceleration is NVIDIA-only.",
        "BS-RoFormer + GAME Large（約 1.1 GB）。ハモリ・MIDI 精度とも最高ですが大容量・低速で、分離の GPU 加速は NVIDIA 専用です。",
    ),
    "BS-RoFormer 頂規分離（約 0.8 GB）；和聲最飽滿，速度較慢且顯卡加速僅限 NVIDIA。": (
        "BS-RoFormer flagship separation (~0.8 GB); fullest harmony, slower, and GPU acceleration is NVIDIA-only.",
        "BS-RoFormer 最高精度分離（約 0.8 GB）。ハモリが最も充実しますが大容量・低速で、GPU 加速は NVIDIA 専用です。",
    ),
    "（目前為 DirectML 環境，選此項將改用 CPU 運算）": (
        "(Running on DirectML: this preset falls back to CPU.)",
        "（現在 DirectML 環境のため、この項目は CPU 動作になります）",
    ),
    "Kim2 MDX + GAME Small（約 165 MB）；速度最快、全顯卡皆可加速，適合純伴奏或快速試聽。": (
        "Kim2 MDX + GAME Small (~165 MB); fastest on all GPUs, great for instrumentals or quick previews.",
        "Kim2 MDX + GAME Small（約 165 MB）。最速・全 GPU 対応で、伴奏作成や試聴に最適です。",
    ),
    "速度最快、體積小（約 120 MB）；全顯卡皆可 ONNX 加速，適合做純伴奏或快速試聽。": (
        "Smallest and fastest (~120 MB); ONNX GPU-accelerated on all GPUs, great for instrumentals or quick previews.",
        "最小・最速（約 120 MB）。全 GPU で ONNX 加速でき、伴奏作成や試聴に最適です。",
    ),
    "Voc_FT ONNX + GAME Medium（約 290 MB）；純 ONNX 均衡推薦，不需 CUDA、全顯卡皆可加速。": (
        "Voc_FT ONNX + GAME Medium (~290 MB); recommended pure-ONNX balance, GPU-accelerated without CUDA.",
        "Voc_FT ONNX + GAME Medium（約 290 MB）。CUDA 不要の推奨バランスで、全 GPU で高速処理できます。",
    ),
    "推薦平衡方案（約 120 MB）；純 ONNX 頂規主唱，不需 CUDA、全顯卡皆可加速。": (
        "Recommended balance (~120 MB); clean pure-ONNX vocals, GPU-accelerated on NVIDIA, AMD & Intel without CUDA.",
        "推奨バランス（約 120 MB）。CUDA 不要の純 ONNX で、NVIDIA / AMD / Intel GPU を問わず高速処理します。",
    ),
    "主唱辨識": ("Lead vocal transcription", "メインボーカルの認識"),
    "標準": ("Standard", "標準"),
    "精細": ("Precise", "精密"),
    "自動判斷和聲聲部": ("Detect harmony parts automatically", "ハモリのパート数を自動判定"),
    "和聲聲部（0 = 關閉）": ("Harmony parts (0 = off)", "ハモリのパート数（0 = オフ）"),
    "自動中": ("Auto", "自動"),
    "BPM（0 = 自動）": ("BPM (0 = auto)", "BPM（0 = 自動）"),
    "節奏對齊（建議 0.3）": ("Timing quantize (0.3 suggested)", "クオンタイズ（推奨 0.3）"),
    "0 · 關閉": ("0 · off", "0 · オフ"),
    "智慧樂譜": ("Smart musical", "スマート楽譜"),
    "柔順": ("Soft pull", "ソフト補正"),
    "歌詞對齊（選配）": ("Lyric alignment (optional)", "歌詞アライメント（任意）"),
    "自動辨識並對齊歌詞": ("Transcribe and align lyrics", "歌詞を自動認識して配置"),
    "日文": ("Japanese", "日本語"),
    "中文": ("Chinese", "中国語"),
    "假名／漢字": ("Kana / Hanzi", "かな／漢字"),
    "羅馬字／拼音": ("Romaji / Pinyin", "ローマ字／ピンイン"),
    "參考歌詞（可留空）": ("Reference lyrics (optional)", "参考歌詞（空欄可）"),
    "貼上歌詞可提高字詞與漢字準確率": ("Paste lyrics to improve kanji and word accuracy", "歌詞を貼ると漢字・単語の精度が上がります"),
    # 右欄
    "處理結果": ("Result", "処理結果"),
    "尚未處理歌曲": ("Nothing processed yet", "まだ曲を処理していません"),
    "貼上連結或上傳音檔即可開始": ("Paste a link or upload a file to begin", "リンクを貼るか音声をアップロードしてください"),
    "正在取消，將在目前步驟完成後停止": ("Cancelling, will stop after the current step", "キャンセル中です。現在の工程が終わると停止します"),
    "取消處理": ("Cancel", "処理をキャンセル"),
    "已取消處理": ("Cancelled", "キャンセルしました"),
    "和聲": ("Harmony", "ハモリ"),
    "{count} 聲部": ("{count}", "{count}"),
    "三軌試聽 · 單軌切換": ("Preview stems · one at a time", "ステム試聴・1トラックずつ"),
    "三軌試聽 · 同步切換": ("Preview stems · synced switch", "ステム試聴・同期切り替え"),
    "開啟資料夾": ("Open folder", "フォルダを開く"),
    "刪除快取": ("Delete cache", "キャッシュ削除"),
    "確認刪除": ("Delete", "削除する"),
    "此曲 {song} · 快取總計 {total}": ("Song {song} · Total cache {total}", "この曲 {song}・キャッシュ合計 {total}"),
    "快取總計 {total}": ("Total cache {total}", "キャッシュ合計 {total}"),
    "這首歌正在處理或排隊中，無法刪除": ("This song is running or queued and cannot be deleted", "処理中または待機中のため削除できません"),
    "確定要刪除「{song}」的所有輸出檔與分軌快取（{size}）嗎？": (
        "Delete all outputs and cached stems for “{song}” ({size})?",
        "「{song}」の書き出しファイルとキャッシュ（{size}）をすべて削除しますか？"),
    "已刪除：{song}": ("Deleted: {song}", "削除しました：{song}"),
    "加入佇列": ("Add to queue", "キューに追加"),
    "已加入佇列：{label}": ("Added to queue: {label}", "キューに追加しました：{label}"),
    "待處理佇列（{count}）": ("Queue ({count})", "待機キュー（{count}）"),
    "正在打包…": ("Zipping…", "圧縮中…"),
    "下載 .dawproject": ("Download .dawproject", ".dawproject をダウンロード"),
    "改用半速 {bpm} BPM 重做 MIDI": ("Redo MIDI at half-time ({bpm} BPM)", "半分の {bpm} BPM で MIDI を作り直す"),
    "改用倍速 {bpm} BPM 重做 MIDI": ("Redo MIDI at double-time ({bpm} BPM)", "倍の {bpm} BPM で MIDI を作り直す"),
    "偵測到轉調區段：{value}": ("Detected key changes: {value}", "転調区間を検出：{value}"),
    "- **偵測到轉調**：{value}": ("- **Key changes**: {value}", "- **転調区間**：{value}"),
    "下載素材包 (.zip)": ("Download pack (.zip)", "素材パックをダウンロード (.zip)"),
    "正在準備...": ("Preparing...", "準備しています..."),
    # 步驟
    "讀取來源": ("Read source", "読み込み"),
    "三軌分離": ("Separation", "3トラック分離"),
    "人聲去混響": ("De-reverb", "リバーブ除去"),
    "拍點與調性": ("Beat & key", "拍とキー"),
    "分軌對齊": ("Alignment", "位置合わせ"),
    "主唱轉譜": ("Lead MIDI", "主旋律 MIDI"),
    "和聲轉譜": ("Harmony MIDI", "ハモリ MIDI"),
    "DAW 打包": ("Packaging", "書き出し"),
    # 訊息
    "已於「{step}」步驟完成後停止；未產生素材包，已完成的分軌快取會保留。": (
        "Stopped after “{step}”. No pack was created; finished stems are kept in the cache.",
        "「{step}」の後で停止しました。素材パックは作成していません。分離済みのデータは保存されます。"),
    "**{task}發生錯誤**": ("**Error: {task}**", "**{task}中にエラーが発生しました**"),
    "完整錯誤紀錄：": ("Full error log: ", "詳しいエラーログ："),
    "處理": ("Processing", "処理"),
    "重做 MIDI": ("Redo MIDI", "MIDI の作り直し"),
    "下載": ("Download", "ダウンロード"),
    "目前已有處理流程執行中": ("A task is already running", "別の処理を実行中です"),
    "請先選擇一首已處理的歌曲": ("Choose a processed song first", "先に処理済みの曲を選んでください"),
    "找不到該曲目的分軌音檔，請重新執行完整流程": (
        "Stems for this song are missing. Please process it again.",
        "この曲の分離データが見つかりません。最初から処理し直してください。"),
    "取消": ("Cancel", "キャンセル"),
    "安裝": ("Install", "インストール"),
    "重試": ("Retry", "再試行"),
    "需要下載": ("Download required", "ダウンロードが必要です"),
    "需要下載約 {size}，要現在安裝嗎？": ("About {size} needs to be downloaded. Install now?", "約 {size} のダウンロードが必要です。今インストールしますか？"),
    "正在下載": ("Downloading", "ダウンロード中"),
    "正在取消…": ("Cancelling…", "キャンセル中…"),
    "正在連線…": ("Connecting…", "接続中…"),
    "請等目前的處理完成後再安裝": ("Wait for the current task to finish before installing", "現在の処理が終わってからインストールしてください"),
    "下載失敗": ("Download failed", "ダウンロードに失敗しました"),
    "請確認網路連線後重試。詳細原因記在 outputs 資料夾的 error_log.txt。": (
        "Check your internet connection and retry. Details are in error_log.txt in the outputs folder.",
        "ネット接続を確認して再試行してください。詳細は outputs フォルダの error_log.txt にあります。"),
    "安裝完成": ("Installed", "インストールしました"),
    "請輸入 YouTube 網址或上傳本地音訊檔案！": (
        "Enter a YouTube link or upload an audio file.", "YouTube のリンクを入力するか、音声ファイルをアップロードしてください。"),
    "YouTube 音訊下載後未找到 WAV 檔案，請確認 FFmpeg 與網址是否正常。": (
        "No WAV file after the YouTube download. Check FFmpeg and the link.",
        "YouTube からの取得後に WAV が見つかりません。FFmpeg とリンクを確認してください。"),
    "分離結果中找不到 ({stem}) 分軌：{files}": ("The ({stem}) stem is missing from the output: {files}", "分離結果に ({stem}) がありません：{files}"),
    # 結果摘要與歌曲資訊
    "製備完成": ("Done", "完了"),
    "沿用分離快取": ("Reused stems", "分離データを再利用"),
    "完成": ("Done", "完了"),
    "手動指定": ("manual", "手動指定"),
    "自動偵測": ("detected", "自動検出"),
    "預設值": ("default", "初期値"),
    "半速參考 {bpm}": ("half-time {bpm}", "半分のテンポ {bpm}"),
    "倍速參考 {bpm}": ("double-time {bpm}", "倍のテンポ {bpm}"),
    "偵測到速度不固定，格線只能大致對齊": ("tempo varies, grid alignment is approximate", "テンポが一定でないため、グリッドはおおよそです"),
    "，": (", ", "、"),
    "Major (大調)": ("Major", "Major (長調)"),
    "Minor (小調)": ("Minor", "Minor (短調)"),
    "{sec} 秒": ("{sec} s", "{sec} 秒"),
    "無（第一拍原本就在格線上）": ("none (the first beat is already on the grid)", "なし（1拍目が最初からグリッド上）"),
    "曲名：{value}": ("Title: {value}", "曲名：{value}"),
    "調性：{value}": ("Key: {value}", "キー：{value}"),
    "拍號：4/4（固定）": ("Time signature: 4/4 (fixed)", "拍子：4/4（固定）"),
    "前置對齊空白：{value}": ("Lead-in silence: {value}", "冒頭の無音：{value}"),
    "  所有 WAV 與 MIDI 最前面都補了同樣長度的靜音，讓第一小節對齊 DAW 格線；": (
        "  All WAV and MIDI files start with the same silence so bar 1 lines up with the DAW grid;",
        "  すべての WAV と MIDI の冒頭に同じ長さの無音を加え、1小節目を DAW のグリッドに合わせています。"),
    "  全部從 0 秒開始擺放即可對齊。": ("  place every file at 0:00.", "  すべて 0 秒の位置に置いてください。"),
    "和聲聲部：{count} 軌": ("Harmony parts: {count}", "ハモリ：{count} パート"),
    "疑似混入和聲區段（建議確認）：{value}": ("Possible harmony bleed (please check): {value}", "ハモリ混入の可能性（要確認）：{value}"),
    "DAW 一鍵開案檔": ("DAW project", "DAW プロジェクト"),
    "REAPER 專案檔": ("REAPER project", "REAPER プロジェクト"),
    "MusicXML 樂譜檔": ("MusicXML score", "MusicXML 楽譜"),
    "OpenUtau 專案檔": ("OpenUtau project", "OpenUtau プロジェクト"),
    "Synthesizer V 專案檔": ("Synthesizer V project", "Synthesizer V プロジェクト"),
    "Vocaloid 專案檔": ("Vocaloid project", "Vocaloid プロジェクト"),
    "- **調性**：{value}": ("- **Key**: {value}", "- **キー**：{value}"),
    "- **BPM**：{value}，固定 4/4 拍": ("- **BPM**: {value}, fixed 4/4", "- **BPM**：{value}、4/4 拍子固定"),
    "- **前置對齊空白**：{value}": ("- **Lead-in silence**: {value}", "- **冒頭の無音**：{value}"),
    "- **和聲聲部**：{count} 軌": ("- **Harmony parts**: {count}", "- **ハモリ**：{count} パート"),
    "- **和聲聲部**：無（0 軌）": ("- **Harmony parts**: none", "- **ハモリ**：なし"),
    "- **疑似和聲混入主唱**：{value}": ("- **Possible harmony bleed into lead**: {value}", "- **メインへのハモリ混入の可能性**：{value}"),
    "（{value}）": (" ({value})", "（{value}）"),
    # 啟動器
    "正在啟動，請稍候…": ("Starting, please wait…", "起動しています。お待ちください…"),
    "Vopre 無法啟動。請重新執行安裝精靈；若仍失敗，請提供記錄檔：\n{path}": (
        "Vopre could not start. Run the setup again; if it still fails, share this log file:\n{path}",
        "Vopre を起動できませんでした。セットアップを再実行し、それでも失敗する場合はこのログをお送りください：\n{path}"),
}

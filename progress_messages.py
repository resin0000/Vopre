"""
EasyCover 進度條文案與定時輪播：
- 每個處理階段各自維護 5 句俏皮文案，進入階段時先隨機挑一句顯示
- 若單一階段耗時較長，背景執行緒會每隔數秒自動輪播同階段的其他文案（不連續重複）
- 透過 contextvars.copy_context() 繼承 Gradio 的事件 context，讓背景輪播能正確更新進度條
"""
import contextvars
import random
import threading


DEFAULT_ROTATE_INTERVAL_SEC = 5.0

STAGE_MESSAGES = {
    "probe_source": [
        "正在翻閱這首歌的身分證...",
        "正在偷偷打聽這首歌叫什麼名字...",
        "正在幫這首歌查戶口建檔...",
        "正在確認這是不是一首正常的音檔...",
        "正在幫這首歌掛號排隊進錄音室...",
    ],
    "prepare_audio": [
        "正在把音檔扛回錄音室...",
        "正在把這首歌轉成電腦聽得懂的波浪...",
        "正在從網路那頭把聲音打包寄過來...",
        "正在把音訊拆箱擺上工作台...",
        "正在幫這首歌換成無損工作服...",
    ],
    "sep_vocals": [
        "正在請樂團先到隔壁休息一下...",
        "正在拿小鑷子把歌手跟樂器分開...",
        "正在把人聲從伴奏堆裡小心撈出來...",
        "正在勸主唱跟伴奏先暫時分居...",
        "正在把吉他、鼓聲跟歌聲各自歸隊...",
    ],
    "sep_karaoke": [
        "正在請和聲天使稍微往旁邊站一點...",
        "正在分辨誰才是站 C 位的主唱...",
        "正在幫主唱跟合音畫楚河漢界...",
        "正在把藏在背後的和聲一一抓出來...",
        "正在幫主唱把這支麥克風清出專屬空間...",
    ],
    "dereverb": [
        "正在把浴室 KTV 回音通通擦乾淨...",
        "正在把歌手請進超安靜無響室...",
        "正在拿吸塵器把多餘的空間回聲吸乾...",
        "正在把殘響掃出錄音室門外...",
        "正在替主唱關掉超浮誇的 Reverb 旋鈕...",
    ],
    "beat_grid": [
        "正在跟著節奏瘋狂點頭算拍子...",
        "正在拿節拍器追著這首歌跑...",
        "正在尋找這首歌的第一下重拍藏在哪...",
        "正在用腳打拍子幫歌曲量 BPM...",
        "正在替整首歌畫上整齊的小節線...",
    ],
    "analyze_key": [
        "正在靠絕對音感猜這首歌是什麼調...",
        "正在拿鋼琴一個鍵一個鍵對音高...",
        "正在破譯伴奏偷偷藏起來的調號密碼...",
        "正在聽伴奏決定要掛幾個升降記號...",
        "正在確認這首歌今天是住大調還是小調...",
    ],
    "pad_stems": [
        "正在幫三條音軌排排站對齊起跑線...",
        "正在把開頭補上剛好的空白讓 DAW 完美貼齊...",
        "正在拿尺把音軌對準格線（強迫症發作中）...",
        "正在叫伴奏、主唱、和聲一起喊「一二三開始」...",
        "正在幫每條分軌對準拍點鎖緊...",
    ],
    "main_midi": [
        "正在把 MIDI 音符重新排列組合...",
        "正在把主唱的旋律拆成一顆顆 MIDI 積木...",
        "正在邊聽主唱唱歌邊瘋狂手抄樂譜...",
        "正在把人聲轉音翻譯成方塊音符...",
        "正在把每個音高塞進鋼琴捲簾的格子裡...",
    ],
    "backing_midi": [
        "正在幫交纏在一起的和聲排座位...",
        "正在解開這團像耳機線一樣打結的和聲...",
        "正在把合音拆成各聲部排排站好...",
        "正在幫每個和聲聲部各自發一張樂譜...",
        "正在防止和聲們唱到一半互相搶位子...",
    ],
    "pack_zip": [
        "正在把分軌、MIDI 跟樂譜通通塞進便當盒...",
        "正在幫你的翻唱素材包繫上蝴蝶結...",
        "正在把所有成品壓縮裝箱準備出貨...",
        "正在最後點名確認沒有漏掉任何一條音軌...",
        "正在把整套翻唱大禮包封箱打包...",
    ],
}


class PlayfulProgress:
    """包裝 gr.Progress：各階段隨機選句，停留較久時於背景定時輪播同階段文案。"""

    def __init__(self, progress, rotate_interval=DEFAULT_ROTATE_INTERVAL_SEC):
        self._progress = progress
        self._interval = max(0.5, float(rotate_interval))
        self._cond = threading.Condition()
        self._closed = False
        self._active = False
        self._generation = 0
        self._value = 0.0
        self._pool = []
        self._idx = 0
        self._suffix = ""
        self._thread = None

    def __enter__(self):
        if self._progress is not None:
            ctx = contextvars.copy_context()
            self._thread = threading.Thread(
                target=ctx.run,
                args=(self._rotate_loop,),
                daemon=True,
                name="easycover-progress-rotator",
            )
            self._thread.start()
        return self

    def __exit__(self, exc_type, exc_val, exc_tb):
        self.close()
        return False

    def close(self):
        with self._cond:
            self._closed = True
            self._active = False
            self._generation += 1
            self._cond.notify_all()
        if self._thread is not None:
            self._thread.join(timeout=1.0)
            self._thread = None

    def stage(self, value, stage_key, suffix="", fallback_desc=None):
        """切到指定階段：隨機洗牌該階段文案並立即顯示第一句，之後定時輪播。"""
        messages = STAGE_MESSAGES.get(stage_key)
        if not messages:
            self(value, desc=f"{fallback_desc or stage_key}{suffix}")
            return

        pool = list(messages)
        random.shuffle(pool)
        with self._cond:
            if self._closed:
                return
            self._generation += 1
            self._value = value
            self._pool = pool
            self._idx = 0
            self._suffix = suffix
            self._active = len(pool) > 1
            self._emit_locked(value, f"{pool[0]}{suffix}")
            self._cond.notify_all()

    def __call__(self, value, desc=None):
        """直接更新固定文案（例如 100% 完成訊息），並暫停輪播。"""
        with self._cond:
            if self._closed:
                return
            self._generation += 1
            self._active = False
            self._value = value
            self._emit_locked(value, desc)
            self._cond.notify_all()

    def _emit_locked(self, value, desc):
        if self._progress is None:
            return
        try:
            self._progress(value, desc=desc)
        except Exception:
            pass

    def _rotate_loop(self):
        while True:
            with self._cond:
                if self._closed:
                    return
                if not self._active or len(self._pool) <= 1:
                    self._cond.wait()
                    continue

                gen = self._generation
                self._cond.wait(timeout=self._interval)
                if self._closed or not self._active or self._generation != gen:
                    continue

                self._idx += 1
                if self._idx >= len(self._pool):
                    last_msg = self._pool[-1]
                    random.shuffle(self._pool)
                    if len(self._pool) > 1 and self._pool[0] == last_msg:
                        self._pool[0], self._pool[1] = self._pool[1], self._pool[0]
                    self._idx = 0

                self._emit_locked(self._value, f"{self._pool[self._idx]}{self._suffix}")


def report_stage(progress, value, stage_key, suffix="", fallback_desc=None):
    """相容 PlayfulProgress 與一般 gr.Progress 的階段回報函式。"""
    if progress is None:
        return
    if hasattr(progress, "stage"):
        progress.stage(value, stage_key, suffix=suffix, fallback_desc=fallback_desc)
        return
    messages = STAGE_MESSAGES.get(stage_key)
    desc = random.choice(messages) if messages else (fallback_desc or stage_key)
    progress(value, desc=f"{desc}{suffix}")

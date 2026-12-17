"""EasyCover 桌面視窗入口：切到專案資料夾、補齊隨附 ffmpeg 路徑，以 NiceGUI 原生視窗啟動。

用 pythonw.exe 執行時沒有終端機視窗：訊息寫進 easycover.log，啟動期間顯示小型等待畫面。
"""
import multiprocessing
import os
import subprocess
import sys
import traceback

from i18n import tr

HOME = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # 原始碼在 src\，資料放上一層
LOG_PATH = os.path.join(HOME, "easycover.log")
NO_CONSOLE = sys.platform == "win32" and sys.stdout is None

# 以下放在模組最外層：視窗子行程重新載入本檔時也需要
if NO_CONSOLE:
    sys.stdout = sys.stderr = open(LOG_PATH, "a", encoding="utf-8", buffering=1)

    # 沒有終端機時，ffmpeg 等外部工具預設會各自彈出黑視窗
    _popen_init = subprocess.Popen.__init__

    def _popen_hidden(self, *args, **kwargs):
        kwargs["creationflags"] = kwargs.get("creationflags", 0) | subprocess.CREATE_NO_WINDOW
        _popen_init(self, *args, **kwargs)

    subprocess.Popen.__init__ = _popen_hidden

# 啟動畫面在另一個行程畫，只用標準庫才能馬上跳出來。
# 玻璃質感是預先畫好的底圖（assets/splash_*.png），文字與進度條在上面即時畫。
# 參數：專案資料夾、提示文字
SPLASH_CODE = """
import ctypes, json, os, sys, time
import tkinter as tk

home, message = sys.argv[1], sys.argv[2]
try:
    ctypes.windll.shcore.SetProcessDpiAwareness(1)  # 高縮放下不模糊
except Exception:
    pass
try:
    with open(os.path.join(home, 'ui_settings.json'), encoding='utf-8') as f:
        dark = json.load(f).get('theme') == 'dark'
except Exception:
    dark = False

root = tk.Tk()
root.withdraw()
dpi = root.winfo_fpixels('1i') / 96 * 100
scale = min((100, 125, 150, 200), key=lambda s: abs(s - dpi))
k = scale / 100
px = lambda v: round(v * k)
w, h = px(420), px(180)
root.overrideredirect(True)
root.attributes('-topmost', True)
root.geometry(f'{w}x{h}+{(root.winfo_screenwidth() - w) // 2}+{(root.winfo_screenheight() - h) // 2}')
canvas = tk.Canvas(root, width=w, height=h, highlightthickness=0, bg='#0B1120' if dark else '#F1F4F9')
canvas.pack()
try:
    image = tk.PhotoImage(file=os.path.join(home, 'assets', f"splash_{'dark' if dark else 'light'}_{scale}.png"))
    canvas.create_image(0, 0, image=image, anchor='nw')
except Exception:
    pass  # 底圖遺失時仍顯示文字
ink, sub, track = ('#F1F5F9', '#94A3B8', '#334155') if dark else ('#0F172A', '#475569', '#CBD3E1')
canvas.create_text(px(112), px(53), text='EasyCover', anchor='w', fill=ink, font=('Segoe UI', -px(28), 'bold'))
canvas.create_text(px(113), px(84), text=message, anchor='w', fill=sub, font=('Microsoft JhengHei UI', -px(13)))

left, right, top, thick = px(45), px(375), px(126), px(6)
canvas.create_line(left, top, right, top, width=thick, fill=track, capstyle='round')
segments, length = 32, (right - left) * 0.42
blue, orange = (37, 99, 235), (194, 65, 12)
parts = []
for i in range(segments):
    color = '#%02x%02x%02x' % tuple(round(a + (b - a) * i / (segments - 1)) for a, b in zip(blue, orange))
    parts.append(canvas.create_line(0, 0, 0, 0, width=thick, fill=color))
started = time.perf_counter()

def animate():
    head = left - length + ((time.perf_counter() - started) / 1.4 % 1) * (right - left + length)
    step = length / segments
    for i, part in enumerate(parts):
        x0 = max(left, min(right, head + i * step))
        x1 = max(left, min(right, head + (i + 1) * step + 1))
        canvas.coords(part, x0, top, x1, top)
        canvas.itemconfigure(part, state='normal' if x1 > x0 else 'hidden')
    root.after(16, animate)

animate()
root.deiconify()
root.update_idletasks()
try:  # Windows 11 圓角
    hwnd = ctypes.windll.user32.GetParent(root.winfo_id())
    ctypes.windll.dwmapi.DwmSetWindowAttribute(hwnd, 33, ctypes.byref(ctypes.c_int(2)), 4)
except Exception:
    pass
root.after(120000, root.destroy)
root.mainloop()
"""


def _focus_existing_window():
    """已經開著一個 EasyCover 時回傳 True，並把它叫到前面。"""
    import ctypes

    kernel32, user32 = ctypes.windll.kernel32, ctypes.windll.user32
    # 以安裝位置區分；控制代碼刻意不關閉，程式結束時系統自動釋放
    name = "EasyCover-" + HOME.replace("\\", "_").replace(":", "").lower()
    kernel32.CreateMutexW(None, False, name)
    if kernel32.GetLastError() != 183:  # ERROR_ALREADY_EXISTS
        return False
    user32.FindWindowW.restype = ctypes.c_void_p
    hwnd = user32.FindWindowW(None, "EasyCover")
    if hwnd:
        user32.ShowWindow(ctypes.c_void_p(hwnd), 9)
        user32.SetForegroundWindow(ctypes.c_void_p(hwnd))
    return True


def main():
    os.chdir(HOME)
    os.environ["PATH"] = os.path.join(HOME, "ffmpeg") + os.pathsep + os.environ.get("PATH", "")

    splash = None
    if NO_CONSOLE:
        sys.stdout.seek(0)
        sys.stdout.truncate()
        splash = subprocess.Popen([sys.executable, "-c", SPLASH_CODE, HOME, tr("正在啟動，請稍候…")])

    def close_splash():
        if splash is not None and splash.poll() is None:
            splash.kill()

    try:
        import runtime_env  # noqa: F401  # 設定 CPU 使用上限（必須在其他套件之前）

        print("正在啟動 EasyCover，首次載入約需 30～60 秒，請稍候...")
        import app as easycover

        easycover.app.on_connect(close_splash)  # 介面載入完成才收掉等待畫面
        easycover.run_app(native=True)
    except Exception:
        traceback.print_exc()
        close_splash()
        if NO_CONSOLE:
            import ctypes

            ctypes.windll.user32.MessageBoxW(
                None, tr("EasyCover 無法啟動。請重新執行安裝精靈；若仍失敗，請提供記錄檔：\n{path}", path=LOG_PATH),
                "EasyCover", 0x10)
        sys.exit(1)
    finally:
        close_splash()


if __name__ == "__main__":
    multiprocessing.freeze_support()
    if not (sys.platform == "win32" and _focus_existing_window()):
        main()
    os._exit(0)

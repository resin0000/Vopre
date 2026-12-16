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

SPLASH_CODE = """
import sys
import tkinter as tk
root = tk.Tk()
root.overrideredirect(True)
root.attributes('-topmost', True)
w, h = 360, 130
root.geometry(f'{w}x{h}+{(root.winfo_screenwidth() - w) // 2}+{(root.winfo_screenheight() - h) // 2}')
root.configure(bg='#F4F3EE', highlightthickness=2, highlightbackground='#C2410C')
tk.Label(root, text='EasyCover', font=('Segoe UI', 22, 'bold'), bg='#F4F3EE', fg='#141413').pack(pady=(24, 4))
tk.Label(root, text=sys.argv[1], font=('Microsoft JhengHei UI', 11), bg='#F4F3EE', fg='#4A4944').pack()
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
        splash = subprocess.Popen([sys.executable, "-c", SPLASH_CODE, tr("正在啟動，請稍候…")])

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

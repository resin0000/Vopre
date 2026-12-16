"""EasyCover 打包入口：切到 exe 所在資料夾、加入隨附 ffmpeg，以 pywebview 內嵌視窗啟動。"""
import multiprocessing
import os
import sys
import threading
import time
import urllib.request

if __name__ == "__main__":
    multiprocessing.freeze_support()
    home = os.path.dirname(sys.executable) if getattr(sys, "frozen", False) else os.path.dirname(os.path.abspath(__file__))
    os.chdir(home)
    os.environ["PATH"] = os.path.join(home, "ffmpeg") + os.pathsep + os.environ.get("PATH", "")
    import runtime_env  # noqa: F401  # 設定 CPU 執行緒上限（必須在其他套件之前）

    print("正在啟動 EasyCover，首次載入約需 30～60 秒，請稍候...")
    import webview
    import app as cs

    server_url = "http://127.0.0.1:7860"

    def _run_gradio():
        favicon = cs.FAVICON_PATH if os.path.isfile(cs.FAVICON_PATH) else None
        cs.app.launch(server_name="127.0.0.1", server_port=7860, inbrowser=False, favicon_path=favicon)

    t = threading.Thread(target=_run_gradio, daemon=True)
    t.start()

    for _ in range(120):
        try:
            with urllib.request.urlopen(server_url, timeout=1) as resp:
                if resp.status == 200:
                    break
        except Exception:
            time.sleep(0.5)

    webview.create_window("EasyCover", server_url, width=1280, height=860, min_size=(960, 640))
    webview.start()

    try:
        cs.app.close()
    except Exception:
        pass
    os._exit(0)

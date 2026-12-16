"""EasyCover 桌面視窗入口（Windows / macOS）：切到專案資料夾、補齊隨附 ffmpeg 路徑，以 NiceGUI 原生視窗啟動。"""
import multiprocessing
import os
import sys

if __name__ == "__main__":
    multiprocessing.freeze_support()
    home = os.path.dirname(sys.executable) if getattr(sys, "frozen", False) else os.path.dirname(os.path.abspath(__file__))
    os.chdir(home)
    os.environ["PATH"] = os.path.join(home, "ffmpeg") + os.pathsep + os.environ.get("PATH", "")
    import runtime_env  # noqa: F401  # 設定 CPU 執行緒上限（必須在其他套件之前）

    print("正在啟動 EasyCover，首次載入約需 30～60 秒，請稍候...")
    import app as easycover

    easycover.run_app(native=True)
    os._exit(0)

"""
執行環境變數設定（必須在 numpy / torch / nicegui 等套件載入「之前」匯入）。

數學函式庫（OpenBLAS、MKL、OpenMP）只會在第一次載入時讀取執行緒上限，
所以 app.py 與 launcher.py 的第一個 import 就是本檔，避免純 CPU 推論佔滿整台電腦。
"""
import os

CPU_THREADS = max(1, (os.cpu_count() or 4) // 2)

for _env_key in (
    "OMP_NUM_THREADS",
    "MKL_NUM_THREADS",
    "OPENBLAS_NUM_THREADS",
    "NUMEXPR_NUM_THREADS",
    "VECLIB_MAXIMUM_THREADS",
):
    os.environ.setdefault(_env_key, str(CPU_THREADS))

os.environ.setdefault("GRADIO_ANALYTICS_ENABLED", "False")

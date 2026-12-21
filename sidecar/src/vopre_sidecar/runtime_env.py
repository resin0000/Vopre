"""
執行環境變數設定（必須在 numpy / torch 等套件載入「之前」匯入）。

數學函式庫（OpenBLAS、MKL、OpenMP）只會在第一次載入時讀取執行緒上限，
所以 app.py 與 launcher.py 的第一個 import 就是本檔，避免純 CPU 推論佔滿整台電腦。
CPU 使用上限固定為 60%：執行緒數照此設定；Windows 另外限制可用核心，ONNX Runtime 也一併受限。
"""
import os
import sys

CPU_LIMIT_PCT = 60
CPU_THREADS = max(1, (os.cpu_count() or 4) * CPU_LIMIT_PCT // 100)

if sys.platform == "win32" and (os.cpu_count() or 0) <= 64:
    import ctypes

    _kernel32 = ctypes.windll.kernel32
    _kernel32.GetCurrentProcess.restype = ctypes.c_void_p
    _kernel32.SetProcessAffinityMask.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
    # 之後啟動的子行程（視窗、ffmpeg）會沿用同一限制
    _kernel32.SetProcessAffinityMask(_kernel32.GetCurrentProcess(), (1 << CPU_THREADS) - 1)

for _env_key in (
    "OMP_NUM_THREADS",
    "MKL_NUM_THREADS",
    "OPENBLAS_NUM_THREADS",
    "NUMEXPR_NUM_THREADS",
    "VECLIB_MAXIMUM_THREADS",
):
    os.environ.setdefault(_env_key, str(CPU_THREADS))

os.environ.setdefault("GRADIO_ANALYTICS_ENABLED", "False")
# Apple GPU (MPS)：PyTorch 還沒在 MPS 上實作的少數運算自動改用 CPU，而不是直接報錯。
# torch 只在載入時讀這個變數；在其他平台沒有作用。
os.environ.setdefault("PYTORCH_ENABLE_MPS_FALLBACK", "1")

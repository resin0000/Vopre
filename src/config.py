"""
Vopre 共用設定與硬體／環境管理：
- NVIDIA CUDA / cuDNN DLL 路徑與 ONNX Runtime 預載
- 路徑與模型常數
- 運算裝置選擇（GPU / CPU）與 GPU 佔空比限速
"""
import runtime_env  # noqa: F401  # 必須最先載入：設定 CPU 執行緒上限

from contextlib import contextmanager
import gc
import os
import sys
import time

from device_utils import detect_device_profile
from runtime_env import CPU_THREADS


def setup_nvidia_dll_paths():
    """註冊 PyTorch CUDA 內建 DLL 路徑，確保 cuDNN 與 CUDA 函式庫正常載入。"""
    venv_base = os.path.dirname(os.path.dirname(sys.executable))
    site_packages = os.path.join(venv_base, "Lib", "site-packages")
    torch_lib = os.path.join(site_packages, "torch", "lib")
    nvidia_base = os.path.join(site_packages, "nvidia")

    bin_dirs = []
    if os.path.exists(torch_lib):
        bin_dirs.append(torch_lib)
    if os.path.exists(nvidia_base):
        for root, dirs, _ in os.walk(nvidia_base):
            if "bin" in dirs:
                bin_dirs.append(os.path.join(root, "bin"))

    for b_path in bin_dirs:
        if hasattr(os, "add_dll_directory"):
            try:
                os.add_dll_directory(b_path)
            except OSError:
                pass

    if bin_dirs:
        os.environ["PATH"] = os.pathsep.join(bin_dirs) + os.pathsep + os.environ.get("PATH", "")


setup_nvidia_dll_paths()

import onnxruntime as ort  # noqa: E402
from basic_pitch import ICASSP_2022_MODEL_PATH  # noqa: E402

if hasattr(ort, "preload_dlls"):
    _torch_lib = (
        os.path.join(getattr(sys, "_MEIPASS", ""), "torch", "lib")
        if getattr(sys, "frozen", False)
        else os.path.join(os.path.dirname(os.path.dirname(sys.executable)), "Lib", "site-packages", "torch", "lib")
    )
    if os.path.isdir(_torch_lib):
        ort.preload_dlls(directory=_torch_lib)

try:
    import torch
    HAS_TORCH = True
    torch.set_num_threads(CPU_THREADS)
except ImportError:
    HAS_TORCH = False


# ---------------------------------------------------------------------------
# 路徑（打包成 exe 時以執行檔所在資料夾為基準）
# ---------------------------------------------------------------------------
APP_HOME = os.path.dirname(sys.executable) if getattr(sys, "frozen", False) else os.getcwd()
BASE_OUTPUT_DIR = os.path.join(APP_HOME, "outputs")
MODEL_DIR = os.path.join(APP_HOME, "models")
ERROR_LOG_PATH = os.path.join(BASE_OUTPUT_DIR, "error_log.txt")
os.makedirs(BASE_OUTPUT_DIR, exist_ok=True)
os.makedirs(MODEL_DIR, exist_ok=True)


# ---------------------------------------------------------------------------
# 分離模型
# ---------------------------------------------------------------------------
# 品質版（RoFormer）：第一階段全人聲／伴奏 + 第二階段主唱／和聲
ROFORMER_VOCAL_MODEL = "model_bs_roformer_ep_317_sdr_12.9755.ckpt"

# 第二階段：主唱 / 和聲（輸出 (Vocals) = 主唱、(Instrumental) = 和聲）。
# 2026-12-17 實聽比較後由 aufr33 改為 anvuew。三個 Karaoke 模型平均融合（aufr33、gabox_v2、becruily）
# 測過較差；分離前先去混響／去回音也較差（和聲被當成殘響拿掉），所以直接分離原始人聲。
KARAOKE_MODEL_NAME = "bs_roformer_karaoke_anvuew.ckpt"

# 效能版（MDX 輕量）：體積約 120 MB、速度大幅加快，適合 CPU／筆電／普及使用
MDX_VOCAL_MODEL = "Kim_Vocal_2.onnx"
MDX_VOCFT_MODEL = "UVR-MDX-NET-Voc_FT.onnx"
MDX_KARAOKE_MODEL = "UVR_MDXNET_KARA_2.onnx"

DEREVERB_MODEL_NAME = "UVR-DeEcho-DeReverb.pth"
DEREVERB_ONNX_MODEL_NAME = "Reverb_HQ_By_FoxJoy.onnx"

SEP_MODES = {
    "fast": {
        "label": "輕量版（Kim2 MDX + GAME Small，約 165 MB）",
        "quality_name": "MDX (Kim_Vocal_2 + UVR_MDXNET_KARA_2)",
        "stage1": MDX_VOCAL_MODEL,
        "stage2": MDX_KARAOKE_MODEL,
        "game_size": "small",
    },
    "balanced": {
        "label": "平衡版（Voc_FT ONNX + GAME Medium，約 290 MB）",
        "quality_name": "MDX (UVR-MDX-NET-Voc_FT + UVR_MDXNET_KARA_2)",
        "stage1": MDX_VOCFT_MODEL,
        "stage2": MDX_KARAOKE_MODEL,
        "game_size": "medium",
    },
    "quality": {
        "label": "最高精度版（BS-RoFormer + GAME Large，約 1.1 GB）",
        "quality_name": "BS-RoFormer + BS-RoFormer Karaoke (anvuew)",
        "stage1": ROFORMER_VOCAL_MODEL,
        "stage2": KARAOKE_MODEL_NAME,
        "game_size": "large",
    },
}
SEP_MODE_CHOICES = [(info["label"], key) for key, info in SEP_MODES.items()]
DEFAULT_SEP_MODE = "fast"

# 寫進每首歌的快取資料；分離設定改變時，舊快取會因名稱不同而自動重新分離。
SEP_QUALITY_NAME = SEP_MODES["quality"]["quality_name"]


def normalize_sep_mode(sep_mode):
    mode = str(sep_mode or DEFAULT_SEP_MODE).strip().lower()
    return mode if mode in SEP_MODES else DEFAULT_SEP_MODE


def get_sep_mode_info(sep_mode):
    return SEP_MODES[normalize_sep_mode(sep_mode)]


def game_size_for_sep_mode(sep_mode):
    """分軌品質與主唱轉譜模型一一對應：fast→small、balanced→medium、quality→large。"""
    return get_sep_mode_info(sep_mode)["game_size"]


def is_sep_mode_installed(sep_mode, model_dir=MODEL_DIR):
    info = get_sep_mode_info(sep_mode)
    return (
        os.path.isfile(os.path.join(model_dir, info["stage1"]))
        and os.path.isfile(os.path.join(model_dir, info["stage2"]))
    )


def pick_default_sep_mode(model_dir=MODEL_DIR):
    """本機已安裝的模型依 CUDA / DirectML 優先沿用；都未裝時預設輕量快速版。"""
    if DEVICE_PROFILE.backend == "cuda" and is_sep_mode_installed("quality", model_dir):
        return "quality"
    if is_sep_mode_installed("balanced", model_dir):
        return "balanced"
    if is_sep_mode_installed("fast", model_dir):
        return "fast"
    if is_sep_mode_installed("quality", model_dir):
        return "quality"
    return DEFAULT_SEP_MODE


def resolve_dereverb_model(model_dir=MODEL_DIR):
    """CUDA 環境沿用 UVR-DeEcho-DeReverb.pth；DirectML 環境優先選用純 ONNX 去混響模型以吃滿顯卡加速。"""
    if DEVICE_PROFILE.backend == "dml":
        if os.path.isfile(os.path.join(model_dir, DEREVERB_ONNX_MODEL_NAME)):
            return DEREVERB_ONNX_MODEL_NAME
        if not os.path.isfile(os.path.join(model_dir, DEREVERB_MODEL_NAME)):
            return DEREVERB_ONNX_MODEL_NAME
    elif os.path.isfile(os.path.join(model_dir, DEREVERB_ONNX_MODEL_NAME)) and not os.path.isfile(os.path.join(model_dir, DEREVERB_MODEL_NAME)):
        return DEREVERB_ONNX_MODEL_NAME
    return DEREVERB_MODEL_NAME

# 拍點偵測模型（beat_this）。models 資料夾內有就用本機檔，否則首次執行自動下載。
BEAT_THIS_CHECKPOINT = os.path.join(MODEL_DIR, "beat_this-final0.ckpt")


# ---------------------------------------------------------------------------
# 匯出格式
# ---------------------------------------------------------------------------
EXPORT_FORMAT_CHOICES = [
    ("Studio One / Bitwig / Fender Studio (.dawproject)", "dawproject"),
    ("REAPER 專案檔 (.rpp)", "rpp"),
    ("MusicXML 樂譜 (.musicxml)", "musicxml"),
    ("OpenUtau 專案檔 (.ustx)", "ustx"),
    ("Synthesizer V 專案檔 (.svp)", "svp"),
    ("Vocaloid 專案檔 (.vsqx)", "vsqx"),
]
DEFAULT_EXPORT_FORMATS = []  # 預設不勾：不需要專案檔的人不用另外取消


def get_basic_pitch_onnx_path():
    default_path = str(ICASSP_2022_MODEL_PATH)
    onnx_candidate = default_path + ".onnx"
    if os.path.exists(onnx_candidate):
        return onnx_candidate
    pkg_dir = os.path.dirname(default_path)
    if os.path.exists(pkg_dir):
        for fname in os.listdir(pkg_dir):
            if fname.endswith(".onnx"):
                return os.path.join(pkg_dir, fname)
    return ICASSP_2022_MODEL_PATH


BP_MODEL_PATH = get_basic_pitch_onnx_path()


def clear_memory():
    gc.collect()
    if HAS_TORCH and torch.cuda.is_available():
        torch.cuda.empty_cache()


# ---------------------------------------------------------------------------
# 運算裝置
# ---------------------------------------------------------------------------
DEVICE_PROFILE = detect_device_profile()


def detect_compute_device():
    """偵測目前硬體運算裝置，回傳 (是否啟用 GPU, 狀態說明文字)。"""
    profile = detect_device_profile()
    if profile.backend == "cuda":
        return True, "GPU 加速中 ({name})"
    if profile.backend == "dml":
        return True, "DirectML 加速中 ({name})"
    if HAS_TORCH and torch.version.cuda is None and "DmlExecutionProvider" not in ort.get_available_providers():
        # 安裝時選的是純 CPU 版，不是故障
        return False, "CPU 版（3 分鐘的歌約需 6 分鐘以上）"
    return False, "偵測不到顯示卡，改用 CPU（請更新 NVIDIA 驅動程式）"


USE_GPU, DEVICE_STATUS_TEXT = detect_compute_device()
# 狀態文字是翻譯用的原文，顯示時代入顯示卡名稱
GPU_NAME = DEVICE_PROFILE.adapter_name or "CPU"


def resolve_compute_device(device_choice="auto"):
    """依使用者選擇與硬體環境決定是否啟用 GPU，並回傳 (use_gpu, 狀態文字)。"""
    if device_choice == "cpu":
        return False, "CPU 模式運行（使用者指定）"
    if device_choice == "gpu":
        if USE_GPU:
            return True, DEVICE_STATUS_TEXT
        return False, "CPU 模式運行（未偵測到可用 CUDA，已自動退回）"
    return USE_GPU, DEVICE_STATUS_TEXT


@contextmanager
def compute_device_context(use_gpu):
    """若強制使用 CPU，暫時隱藏 CUDA。（同一時間只會有一條處理流程，見 app.py）"""
    if use_gpu:
        yield
        return

    orig_cuda_avail = torch.cuda.is_available if HAS_TORCH else None
    orig_ort_providers = ort.get_available_providers
    try:
        if HAS_TORCH:
            torch.cuda.is_available = lambda: False
        ort.get_available_providers = lambda: ["CPUExecutionProvider"]
        yield
    finally:
        ort.get_available_providers = orig_ort_providers
        if HAS_TORCH:
            torch.cuda.is_available = orig_cuda_avail


# ---------------------------------------------------------------------------
# GPU 佔空比限速
# ---------------------------------------------------------------------------
# 做法：每做完一段 GPU 運算，就依「工作時間 × 休息倍率」補睡一下。
#
# 限速掛鉤（torch forward hook / ONNX session.run 包裝）一旦掛上就永久保留，
# 但每次觸發時才讀取下面這個「目前倍率」。所以被快取重複使用的模型
# （GAME、TorchFCPE、beat_this）也會跟著每次處理時的滑桿設定走；
# 處理結束後倍率歸零，掛鉤自動變成不做事。
_THROTTLE_SLICE_SEC = 0.03   # 每累積這麼久的 GPU 工作才檢查一次
_THROTTLE_MAX_SLEEP = 0.25   # 單次最多休息秒數
_throttle_state = {"pause_factor": 0.0, "busy_since": None}


def _sleep_after_gpu_work(busy_sec):
    factor = _throttle_state["pause_factor"]
    if factor > 0 and busy_sec > 0.005:
        time.sleep(min(busy_sec * factor, _THROTTLE_MAX_SLEEP))


def _torch_forward_hook(_module, _inputs, _outputs):
    if _throttle_state["pause_factor"] <= 0:
        return
    now = time.perf_counter()
    if _throttle_state["busy_since"] is None:
        _throttle_state["busy_since"] = now
        return
    if now - _throttle_state["busy_since"] < _THROTTLE_SLICE_SEC:
        return
    torch.cuda.synchronize()  # 等 GPU 真的做完，量到的時間才準
    _sleep_after_gpu_work(time.perf_counter() - _throttle_state["busy_since"])
    _throttle_state["busy_since"] = time.perf_counter()


def _wrap_ort_session_run(session):
    orig_run = session.run

    def _throttled_run(*args, **kwargs):
        t0 = time.perf_counter()
        result = orig_run(*args, **kwargs)
        _sleep_after_gpu_work(time.perf_counter() - t0)
        return result

    session.run = _throttled_run


@contextmanager
def gpu_throttle(limit_pct=100):
    """
    在這個區塊內：
    - 設定目前限速倍率（100% = 不限速）
    - 區塊內新建立的 torch 模型與 ONNX session 都會掛上限速掛鉤
    """
    if not (HAS_TORCH and torch.cuda.is_available()):
        yield
        return

    limit_pct = max(25, min(100, int(limit_pct or 100)))
    duty_ratio = limit_pct / 100.0
    _throttle_state["pause_factor"] = 0.0 if limit_pct >= 99 else (1.0 - duty_ratio) / duty_ratio
    _throttle_state["busy_since"] = None

    orig_module_init = torch.nn.Module.__init__
    orig_ort_init = ort.InferenceSession.__init__

    def _patched_module_init(self, *args, **kwargs):
        orig_module_init(self, *args, **kwargs)
        # torch 內建的小積木（Linear、Conv…）不用掛，只掛自訂的模型類別，避免過度頻繁觸發
        if not type(self).__module__.startswith("torch.nn.modules"):
            try:
                self.register_forward_hook(_torch_forward_hook)
            except Exception:
                pass

    def _patched_ort_init(self, *args, **kwargs):
        orig_ort_init(self, *args, **kwargs)
        _wrap_ort_session_run(self)

    torch.nn.Module.__init__ = _patched_module_init
    ort.InferenceSession.__init__ = _patched_ort_init
    try:
        yield
    finally:
        torch.nn.Module.__init__ = orig_module_init
        ort.InferenceSession.__init__ = orig_ort_init
        _throttle_state["pause_factor"] = 0.0
        _throttle_state["busy_since"] = None

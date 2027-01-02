"""
Vopre 共用設定與硬體／環境管理：
- NVIDIA CUDA / cuDNN DLL 路徑與 ONNX Runtime 預載
- 路徑與模型常數
- 運算裝置選擇（GPU / CPU）與 GPU 佔空比限速
"""
import gc
import os
import sysconfig
import time
from contextlib import contextmanager

from . import runtime_env  # noqa: F401  # 必須最先載入：設定 CPU 執行緒上限
from .local_models import LEAP_XE_VOCAL_MODEL
from .runtime_env import CPU_THREADS

SITE_PACKAGES = sysconfig.get_paths()["purelib"]


def setup_nvidia_dll_paths():
    """註冊 PyTorch CUDA 內建 DLL 路徑，確保 cuDNN 與 CUDA 函式庫正常載入。"""
    site_packages = SITE_PACKAGES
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
    _torch_lib = os.path.join(SITE_PACKAGES, "torch", "lib")
    if os.path.isdir(_torch_lib):
        ort.preload_dlls(directory=_torch_lib)

try:
    import torch
    HAS_TORCH = True
    torch.set_num_threads(CPU_THREADS)
except ImportError:
    HAS_TORCH = False


# ---------------------------------------------------------------------------
# 路徑：由前端以環境變數指定（都在使用者選的資料夾裡）；直接執行時用目前資料夾
# ---------------------------------------------------------------------------
APP_HOME = os.environ.get("VOPRE_DATA_DIR") or os.getcwd()
BASE_OUTPUT_DIR = os.environ.get("VOPRE_SONGS_DIR") or os.path.join(APP_HOME, "songs")
MODEL_DIR = os.environ.get("VOPRE_MODELS_DIR") or os.path.join(APP_HOME, "models")
# 每首歌的快取（原始分軌、去混響、meta.json）一律放在資料夾裡，不跟著輸出資料夾走
SONG_CACHE_DIR = os.environ.get("VOPRE_SONG_CACHE_DIR") or os.path.join(APP_HOME, "cache", "songs")
os.makedirs(BASE_OUTPUT_DIR, exist_ok=True)
os.makedirs(SONG_CACHE_DIR, exist_ok=True)
os.makedirs(MODEL_DIR, exist_ok=True)


# ---------------------------------------------------------------------------
# 分離模型
# ---------------------------------------------------------------------------
# 品質版（RoFormer）：第一階段全人聲／伴奏 + 第二階段主唱／和聲
# 2026-12-29 由 BS-RoFormer 1297 + anvuew 改成 Leap Xe + Gabox：Leap Xe 較小較快；Gabox 實聽時
# 主唱比較不會漏進和聲。
QUALITY_VOCAL_MODEL = LEAP_XE_VOCAL_MODEL
QUALITY_KARAOKE_MODEL = "mel_band_roformer_karaoke_gabox.ckpt"

# 第二階段：主唱 / 和聲（輸出 (Vocals) = 主唱、(Instrumental) = 和聲）。
# 2026-12-17 實聽比較後由 aufr33 改為 anvuew。三個 Karaoke 模型平均融合（aufr33、gabox_v2、becruily）
# 測過較差；分離前先去混響／去回音也較差（和聲被當成殘響拿掉），所以直接分離原始人聲。
KARAOKE_MODEL_NAME = "bs_roformer_karaoke_anvuew.ckpt"

# 效能版（MDX 輕量）：體積約 120 MB、速度大幅加快，適合 CPU／筆電／普及使用
MDX_VOCAL_MODEL = "Kim_Vocal_2.onnx"
MDX_VOCFT_MODEL = "UVR-MDX-NET-Voc_FT.onnx"
MDX_KARAOKE_MODEL = "UVR_MDXNET_KARA_2.onnx"

DEREVERB_MODEL_NAME = "UVR-DeEcho-DeReverb.pth"

# Optional step 3: de-reverb the lead vocal copy MIDI is made from (never the backing: it strips harmony; the stems in the pack
# stay as separated). The app's automatic mode picks the model by tier (fast / balanced / quality,
# the same names as SEP_MODES) and strength: "balanced" keeps a little room, "heavy" takes out the
# most. The fast tier uses the small VR models; the others anvuew's Mel-RoFormers (about 870 MB;
# SDR 18.81 for "less aggressive", 19.17 for the full one on his de-reverb test set).
_MBR_DEREVERB = {
    "balanced": "dereverb_mel_band_roformer_less_aggressive_anvuew_sdr_18.8050.ckpt",
    "heavy": "dereverb_mel_band_roformer_anvuew_sdr_19.1729.ckpt",
}
DEREVERB_TIERS = {
    "fast": {"balanced": "UVR-De-Reverb-aufr33-jarredou.pth", "heavy": DEREVERB_MODEL_NAME},
    "balanced": dict(_MBR_DEREVERB),
    "quality": dict(_MBR_DEREVERB),
}
# What job.run uses when the request leaves dereverb out (what every job did before it was optional).
DEFAULT_DEREVERB = DEREVERB_MODEL_NAME

SEP_MODES = {
    "fast": {
        "quality_name": "MDX (Kim_Vocal_2 + UVR_MDXNET_KARA_2)",
        "stage1": MDX_VOCAL_MODEL,
        "stage2": MDX_KARAOKE_MODEL,
    },
    "balanced": {
        "quality_name": "UVR-MDX-NET-Voc_FT + BS-RoFormer Karaoke (anvuew)",
        "stage1": MDX_VOCFT_MODEL,
        "stage2": KARAOKE_MODEL_NAME,
    },
    "quality": {
        "quality_name": "BS-RoFormer Leap Xe + MelBand RoFormer Karaoke (Gabox)",
        "stage1": QUALITY_VOCAL_MODEL,
        "stage2": QUALITY_KARAOKE_MODEL,
    },
}
DEFAULT_SEP_MODE = "fast"


def normalize_sep_mode(sep_mode):
    mode = str(sep_mode or DEFAULT_SEP_MODE).strip().lower()
    return mode if mode in SEP_MODES else DEFAULT_SEP_MODE


def get_sep_mode_info(sep_mode):
    return SEP_MODES[normalize_sep_mode(sep_mode)]


def resolve_sep_mode(sep_mode, custom_sep=None):
    """
    {"stage1", "stage2", "quality_name"} for a preset, or for sep_mode "custom" the user's pair
    custom_sep = {"vocals": model id, "karaoke": model id}. quality_name is the stem-cache key, so it
    names both models: another pair never reuses old stems. A custom pair equal to a preset reuses
    that preset's key (and its cached stems).
    """
    if sep_mode != "custom":
        return get_sep_mode_info(sep_mode)
    stage1, stage2 = custom_sep["vocals"], custom_sep["karaoke"]
    for info in SEP_MODES.values():
        if (info["stage1"], info["stage2"]) == (stage1, stage2):
            return info
    return {"quality_name": f"Custom ({stage1} + {stage2})", "stage1": stage1, "stage2": stage2}


# 拍點偵測模型（beat_this），由前端下載到 models 資料夾（見 models.py）。
BEAT_THIS_CHECKPOINT = os.path.join(MODEL_DIR, "beat_this-final0.ckpt")


# ---------------------------------------------------------------------------
# 匯出格式
# ---------------------------------------------------------------------------
PROJECT_FORMATS = frozenset({"dawproject", "rpp"})  # 有勾時分軌要對齊小節格線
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

# 和聲音符偵測引擎："dettato"（預設：Dettato 當骨架，Basic Pitch 補音）或 "basic_pitch"（舊版，只用 Basic Pitch）。
# 沒有對應的設定介面；除錯或比較時用環境變數 VOPRE_BACKING_ENGINE 切換。
BACKING_ENGINES = ("dettato", "basic_pitch")
BACKING_ENGINE = (os.environ.get("VOPRE_BACKING_ENGINE") or "dettato").strip().lower()
if BACKING_ENGINE not in BACKING_ENGINES:
    BACKING_ENGINE = "dettato"


def mps_available():
    """Apple Silicon 的 GPU（Metal Performance Shaders）可用。每次呼叫都重新查，強制 CPU 時才擋得住。"""
    try:
        return bool(HAS_TORCH and torch.backends.mps.is_available())
    except Exception:
        return False


def torch_device(use_gpu=True):
    """PyTorch 模型要放的裝置：NVIDIA → "cuda"，Apple Silicon → "mps"，其他或不用 GPU → "cpu"。"""
    if use_gpu and HAS_TORCH:
        if torch.cuda.is_available():
            return "cuda"
        if mps_available():
            return "mps"
    return "cpu"


def clear_memory():
    gc.collect()
    if HAS_TORCH and torch.cuda.is_available():
        torch.cuda.empty_cache()
    elif mps_available():
        torch.mps.empty_cache()


# ---------------------------------------------------------------------------
# 運算裝置
# ---------------------------------------------------------------------------
from .device_utils import detect_device_profile  # noqa: E402  # 匯入 onnxruntime，要在 DLL 路徑設定之後

DEVICE_PROFILE = detect_device_profile()


def detect_compute_device():
    """
    偵測運算裝置，回傳 (是否啟用 GPU, 狀態代碼)。
    只看 torch：onnxruntime-gpu 在沒有顯示卡的電腦上也會列出 CUDAExecutionProvider。
    狀態代碼：cuda | mps（Apple Silicon GPU）| cpu_build（安裝的是 CPU 版）| no_gpu（CUDA 版但偵測不到顯示卡）
    """
    if HAS_TORCH and torch.cuda.is_available():
        return True, "cuda"
    if mps_available():
        return True, "mps"
    if HAS_TORCH and torch.version.cuda is None:  # 安裝時選的是 CPU 版，不是故障
        return False, "cpu_build"
    return False, "no_gpu"


def _apple_chip_name():
    """例如 "Apple M2 Pro"；查不到時回傳 "Apple GPU"。"""
    import subprocess

    try:
        out = subprocess.run(
            ["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True, timeout=3
        ).stdout.strip()
        return out or "Apple GPU"
    except Exception:
        return "Apple GPU"


USE_GPU, DEVICE_STATUS = detect_compute_device()
if DEVICE_STATUS == "cuda":
    GPU_NAME = torch.cuda.get_device_name(0)
elif DEVICE_STATUS == "mps":
    GPU_NAME = _apple_chip_name()
else:
    GPU_NAME = None


def resolve_compute_device(device_choice="auto"):
    """依使用者選擇與硬體環境決定是否啟用 GPU，回傳 (use_gpu, 狀態代碼)。"""
    if device_choice == "cpu":
        return False, "user_cpu"
    return USE_GPU, DEVICE_STATUS


@contextmanager
def compute_device_context(use_gpu):
    """
    若強制使用 CPU，暫時隱藏 CUDA 與 Apple GPU（MPS）。分離套件與 Dettato 會自己挑裝置，
    所以要從 torch 的偵測函式擋。（同一時間只會有一條處理流程，見 app.py）
    """
    if use_gpu:
        yield
        return

    orig_cuda_avail = torch.cuda.is_available if HAS_TORCH else None
    orig_mps_avail = torch.backends.mps.is_available if HAS_TORCH else None
    orig_ort_providers = ort.get_available_providers
    try:
        if HAS_TORCH:
            torch.cuda.is_available = lambda: False
            torch.backends.mps.is_available = lambda: False
        ort.get_available_providers = lambda: ["CPUExecutionProvider"]
        yield
    finally:
        ort.get_available_providers = orig_ort_providers
        if HAS_TORCH:
            torch.cuda.is_available = orig_cuda_avail
            torch.backends.mps.is_available = orig_mps_avail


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
        # 只限速真的跑在 CUDA 上的 session；純 CPU 的 session 不該被拖慢
        try:
            on_cuda = "CUDAExecutionProvider" in self.get_providers()
        except Exception:
            on_cuda = False
        if on_cuda:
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

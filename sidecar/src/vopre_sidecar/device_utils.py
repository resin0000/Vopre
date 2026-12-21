"""
Windows 硬體偵測與 ONNX / PyTorch 後端選擇工具（CUDA / DirectML DXGI / CPU）。

DXGI adapter enumeration adapted from Vocal2Midi (https://github.com/Xiantaidu/Vocal2Midi),
Copyright 2026 Xiantaidu, licensed under the Apache License, Version 2.0.
Extended for Vopre to prioritize NVIDIA CUDA when available and fall back cleanly to
DirectML (AMD / Intel Arc) or CPU.
"""
import ctypes
import os
import sys
from dataclasses import dataclass
from functools import lru_cache

import onnxruntime as ort

MIN_GPU_DEDICATED_VRAM_BYTES = 1 << 30  # 1 GiB
_DXGI_ADAPTER_FLAG_SOFTWARE = 0x2
_DXGI_ERROR_NOT_FOUND = 0x887A0002


@dataclass(frozen=True)
class DxgiAdapterInfo:
    index: int
    name: str
    dedicated_vram_bytes: int
    is_software: bool


@dataclass(frozen=True)
class DeviceProfile:
    """硬體執行環境描述（對應 data-model.md DeviceProfile）。"""
    backend: str                # "cuda" | "dml" | "cpu"
    adapter_index: int | None
    adapter_name: str
    dedicated_vram_bytes: int
    supports_torch_gpu: bool
    supports_onnx_gpu: bool


class _GUID(ctypes.Structure):
    _fields_ = [
        ("Data1", ctypes.c_uint32),
        ("Data2", ctypes.c_uint16),
        ("Data3", ctypes.c_uint16),
        ("Data4", ctypes.c_ubyte * 8),
    ]


class _LUID(ctypes.Structure):
    _fields_ = [("LowPart", ctypes.c_uint32), ("HighPart", ctypes.c_int32)]


class _DXGI_ADAPTER_DESC1(ctypes.Structure):
    _fields_ = [
        ("Description", ctypes.c_wchar * 128),
        ("VendorId", ctypes.c_uint32),
        ("DeviceId", ctypes.c_uint32),
        ("SubSysId", ctypes.c_uint32),
        ("Revision", ctypes.c_uint32),
        ("DedicatedVideoMemory", ctypes.c_size_t),
        ("DedicatedSystemMemory", ctypes.c_size_t),
        ("SharedSystemMemory", ctypes.c_size_t),
        ("AdapterLuid", _LUID),
        ("Flags", ctypes.c_uint32),
    ]


_IID_IDXGIFactory1 = _GUID(
    0x770AAE78,
    0xF26F,
    0x4DBA,
    (ctypes.c_ubyte * 8)(0xA8, 0x29, 0x25, 0x3C, 0x83, 0xD1, 0xB3, 0x87),
)


def _hresult_code(value: int) -> int:
    return ctypes.c_uint32(value).value


def _call_com_method(obj, method_index: int, restype, argtypes, *args):
    vtable = ctypes.cast(obj, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents
    func_ptr = int(vtable[method_index])
    func = ctypes.WINFUNCTYPE(restype, *argtypes)(func_ptr)
    return func(*args)


def _release_com(obj) -> None:
    if obj is None or not getattr(obj, "value", None):
        return
    _call_com_method(obj, 2, ctypes.c_ulong, [ctypes.c_void_p], obj)


@lru_cache(maxsize=1)
def _enumerate_dxgi_adapters() -> tuple[DxgiAdapterInfo, ...]:
    """透過 Windows DXGI 列舉本機顯示卡（含專用 VRAM 大小與是否為軟體算圖器）。"""
    if sys.platform != "win32" or not hasattr(ctypes, "WinDLL"):
        return ()
    try:
        dxgi = ctypes.WinDLL("dxgi")
    except OSError:
        return ()

    create_factory = dxgi.CreateDXGIFactory1
    create_factory.argtypes = [ctypes.POINTER(_GUID), ctypes.POINTER(ctypes.c_void_p)]
    create_factory.restype = ctypes.c_long

    factory = ctypes.c_void_p()
    adapters: list[DxgiAdapterInfo] = []
    try:
        hr = create_factory(ctypes.byref(_IID_IDXGIFactory1), ctypes.byref(factory))
        if hr < 0 or not factory.value:
            return ()

        adapter_index = 0
        while True:
            adapter = ctypes.c_void_p()
            hr = _call_com_method(
                factory,
                12,  # IDXGIFactory1::EnumAdapters1
                ctypes.c_long,
                [ctypes.c_void_p, ctypes.c_uint32, ctypes.POINTER(ctypes.c_void_p)],
                factory,
                adapter_index,
                ctypes.byref(adapter),
            )
            if _hresult_code(hr) == _DXGI_ERROR_NOT_FOUND:
                break
            if hr < 0 or not adapter.value:
                break
            try:
                desc = _DXGI_ADAPTER_DESC1()
                hr_desc = _call_com_method(
                    adapter,
                    10,  # IDXGIAdapter1::GetDesc1
                    ctypes.c_long,
                    [ctypes.c_void_p, ctypes.POINTER(_DXGI_ADAPTER_DESC1)],
                    adapter,
                    ctypes.byref(desc),
                )
                if hr_desc >= 0:
                    adapters.append(
                        DxgiAdapterInfo(
                            index=adapter_index,
                            name=str(desc.Description).rstrip("\x00").strip() or f"Adapter {adapter_index}",
                            dedicated_vram_bytes=int(desc.DedicatedVideoMemory),
                            is_software=bool(desc.Flags & _DXGI_ADAPTER_FLAG_SOFTWARE),
                        )
                    )
            finally:
                _release_com(adapter)
            adapter_index += 1
    except Exception:
        return ()
    finally:
        _release_com(factory)

    return tuple(adapters)


def select_preferred_gpu_adapter(
    adapters: tuple[DxgiAdapterInfo, ...] | None = None,
    min_dedicated_vram_bytes: int = MIN_GPU_DEDICATED_VRAM_BYTES,
) -> DxgiAdapterInfo | None:
    """從 DXGI 清單挑出獨立顯存 >= 1 GiB 且非軟體算圖器的最高顯存顯示卡。"""
    items = _enumerate_dxgi_adapters() if adapters is None else adapters
    eligible = [
        ad for ad in items
        if not ad.is_software and ad.dedicated_vram_bytes >= int(min_dedicated_vram_bytes)
    ]
    if not eligible:
        return None
    return max(eligible, key=lambda ad: (ad.dedicated_vram_bytes, -ad.index))


def detect_device_profile() -> DeviceProfile:
    """偵測目前可用的運算後端：CUDA > DirectML (AMD/Intel) > CPU。"""
    try:
        import torch
        torch_cuda = bool(torch.cuda.is_available())
    except ImportError:
        torch = None  # type: ignore[assignment]
        torch_cuda = False

    avail = set(ort.get_available_providers())

    if torch_cuda:
        name = "NVIDIA CUDA"
        vram = 0
        try:
            name = str(torch.cuda.get_device_name(0))
            vram = int(torch.cuda.get_device_properties(0).total_memory)
        except Exception:
            pass
        return DeviceProfile(
            backend="cuda",
            adapter_index=0,
            adapter_name=name,
            dedicated_vram_bytes=vram,
            supports_torch_gpu=True,
            supports_onnx_gpu="CUDAExecutionProvider" in avail,
        )

    if "CUDAExecutionProvider" in avail:
        return DeviceProfile(
            backend="cuda",
            adapter_index=0,
            adapter_name="ONNX CUDA",
            dedicated_vram_bytes=0,
            supports_torch_gpu=False,
            supports_onnx_gpu=True,
        )

    if "DmlExecutionProvider" in avail:
        adapter = select_preferred_gpu_adapter()
        if adapter is not None:
            return DeviceProfile(
                backend="dml",
                adapter_index=adapter.index,
                adapter_name=adapter.name,
                dedicated_vram_bytes=adapter.dedicated_vram_bytes,
                supports_torch_gpu=False,
                supports_onnx_gpu=True,
            )

    return DeviceProfile(
        backend="cpu",
        adapter_index=None,
        adapter_name="CPU",
        dedicated_vram_bytes=0,
        supports_torch_gpu=False,
        supports_onnx_gpu=False,
    )


def resolve_onnx_providers(use_gpu: bool = True) -> list:
    """
    回傳給 ort.InferenceSession(..., providers=...) 使用的執行提供者清單（CUDA -> DirectML -> CPU）。
    macOS 預設用 CPU：GAME 的輸入長度每段不同，CoreML 對這種動態形狀常常更慢或不支援，
    還沒在 Mac 上實測前先不啟用；設 VOPRE_ONNX_COREML=1 可以試用 CoreML。
    """
    if not use_gpu:
        return ["CPUExecutionProvider"]

    avail = set(ort.get_available_providers())
    if "CUDAExecutionProvider" in avail:
        return ["CUDAExecutionProvider", "CPUExecutionProvider"]

    if (
        sys.platform == "darwin"
        and os.environ.get("VOPRE_ONNX_COREML") == "1"
        and "CoreMLExecutionProvider" in avail
    ):
        return ["CoreMLExecutionProvider", "CPUExecutionProvider"]

    if "DmlExecutionProvider" in avail:
        adapter = select_preferred_gpu_adapter()
        if adapter is not None:
            return [("DmlExecutionProvider", {"device_id": str(adapter.index)}), "CPUExecutionProvider"]

    return ["CPUExecutionProvider"]

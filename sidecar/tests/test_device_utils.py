"""Windows DXGI / DirectML / CUDA 裝置選擇單元測試。"""
import sys
import types
import unittest
from unittest.mock import patch

from vopre_sidecar.device_utils import (
    MIN_GPU_DEDICATED_VRAM_BYTES,
    DeviceProfile,
    DxgiAdapterInfo,
    detect_device_profile,
    resolve_onnx_providers,
    select_preferred_gpu_adapter,
)


class DeviceUtilsTests(unittest.TestCase):
    def test_select_preferred_adapter_filters_software_and_low_vram_picks_highest(self):
        adapters = (
            DxgiAdapterInfo(0, "Microsoft Basic Render Driver", 8 << 30, is_software=True),
            DxgiAdapterInfo(1, "Intel UHD Graphics 770", 128 << 20, is_software=False),
            DxgiAdapterInfo(2, "Intel Arc A380", 6 << 30, is_software=False),
            DxgiAdapterInfo(3, "AMD Radeon RX 7800 XT", 16 << 30, is_software=False),
        )
        chosen = select_preferred_gpu_adapter(adapters=adapters)
        self.assertIsNotNone(chosen)
        self.assertEqual(chosen.index, 3)
        self.assertEqual(chosen.name, "AMD Radeon RX 7800 XT")

        # All ineligible -> returns None
        only_bad = (
            DxgiAdapterInfo(0, "Microsoft Basic Render Driver", 8 << 30, is_software=True),
            DxgiAdapterInfo(1, "Integrated Tiny GPU", MIN_GPU_DEDICATED_VRAM_BYTES - 1, is_software=False),
        )
        self.assertIsNone(select_preferred_gpu_adapter(adapters=only_bad))

    def test_resolve_onnx_providers_prioritizes_cuda_over_directml(self):
        dml_adapter = DxgiAdapterInfo(1, "AMD Radeon RX 7800 XT", 16 << 30, is_software=False)
        with patch("vopre_sidecar.device_utils.ort.get_available_providers", return_value=["CUDAExecutionProvider", "DmlExecutionProvider", "CPUExecutionProvider"]), \
             patch("vopre_sidecar.device_utils.select_preferred_gpu_adapter", return_value=dml_adapter):
            self.assertEqual(resolve_onnx_providers(use_gpu=True), ["CUDAExecutionProvider", "CPUExecutionProvider"])
            self.assertEqual(resolve_onnx_providers(use_gpu=False), ["CPUExecutionProvider"])

    def test_resolve_onnx_providers_directml_with_device_id_and_cpu_fallback(self):
        dml_adapter = DxgiAdapterInfo(2, "Intel Arc A770", 16 << 30, is_software=False)
        with patch("vopre_sidecar.device_utils.ort.get_available_providers", return_value=["DmlExecutionProvider", "CPUExecutionProvider"]), \
             patch("vopre_sidecar.device_utils.select_preferred_gpu_adapter", return_value=dml_adapter):
            self.assertEqual(
                resolve_onnx_providers(use_gpu=True),
                [("DmlExecutionProvider", {"device_id": "2"}), "CPUExecutionProvider"],
            )

        with patch("vopre_sidecar.device_utils.ort.get_available_providers", return_value=["DmlExecutionProvider", "CPUExecutionProvider"]), \
             patch("vopre_sidecar.device_utils.select_preferred_gpu_adapter", return_value=None):
            self.assertEqual(resolve_onnx_providers(use_gpu=True), ["CPUExecutionProvider"])

    def test_detect_device_profile_dml_and_cuda_branches(self):
        fake_torch_nocuda = types.SimpleNamespace(
            cuda=types.SimpleNamespace(is_available=lambda: False),
        )
        amd_adapter = DxgiAdapterInfo(0, "AMD Radeon RX 6700 XT", 12 << 30, is_software=False)
        with patch.dict(sys.modules, {"torch": fake_torch_nocuda}), \
             patch("vopre_sidecar.device_utils.ort.get_available_providers", return_value=["DmlExecutionProvider", "CPUExecutionProvider"]), \
             patch("vopre_sidecar.device_utils.select_preferred_gpu_adapter", return_value=amd_adapter):
            prof = detect_device_profile()
            self.assertEqual(
                prof,
                DeviceProfile(
                    backend="dml",
                    adapter_index=0,
                    adapter_name="AMD Radeon RX 6700 XT",
                    dedicated_vram_bytes=12 << 30,
                    supports_torch_gpu=False,
                    supports_onnx_gpu=True,
                ),
            )

        # No GPU providers at all -> safe CPU profile
        with patch.dict(sys.modules, {"torch": fake_torch_nocuda}), \
             patch("vopre_sidecar.device_utils.ort.get_available_providers", return_value=["CPUExecutionProvider"]):
            prof_cpu = detect_device_profile()
            self.assertEqual(prof_cpu.backend, "cpu")
            self.assertFalse(prof_cpu.supports_torch_gpu)
            self.assertFalse(prof_cpu.supports_onnx_gpu)


if __name__ == "__main__":
    unittest.main()

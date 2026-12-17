"""Exit 0 only if both PyTorch and ONNX Runtime can really use the NVIDIA GPU. Run from the app folder."""
import os

import torch

x = torch.ones(256, 256, device="cuda")
assert float((x @ x)[0, 0]) == 256.0

import onnxruntime as ort

if hasattr(ort, "preload_dlls"):
    ort.preload_dlls(directory=os.path.join(os.path.dirname(torch.__file__), "lib"))
session = ort.InferenceSession(os.path.join("models", "Kim_Vocal_2.onnx"),
                               providers=["CUDAExecutionProvider", "CPUExecutionProvider"])
assert "CUDAExecutionProvider" in session.get_providers()

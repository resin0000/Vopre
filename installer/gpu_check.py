"""Exit 0 if either CUDA (PyTorch+ORT) or DirectML (ORT) can run on the GPU."""
import os

import onnxruntime as ort

providers = set(ort.get_available_providers())
if "CUDAExecutionProvider" in providers:
    import torch

    x = torch.ones(256, 256, device="cuda")
    assert float((x @ x)[0, 0]) == 256.0
    if hasattr(ort, "preload_dlls"):
        ort.preload_dlls(directory=os.path.join(os.path.dirname(torch.__file__), "lib"))
    session = ort.InferenceSession(os.path.join("models", "Kim_Vocal_2.onnx"),
                                   providers=["CUDAExecutionProvider", "CPUExecutionProvider"])
    assert "CUDAExecutionProvider" in session.get_providers()
elif "DmlExecutionProvider" in providers:
    opts = ort.SessionOptions()
    opts.enable_mem_pattern = False
    opts.enable_cpu_mem_arena = False
    session = ort.InferenceSession(os.path.join("models", "Kim_Vocal_2.onnx"),
                                   sess_options=opts,
                                   providers=["DmlExecutionProvider", "CPUExecutionProvider"])
    assert "DmlExecutionProvider" in session.get_providers()
else:
    raise RuntimeError(f"No GPU execution provider available: {sorted(providers)}")

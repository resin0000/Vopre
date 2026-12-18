"""Bridge adapter routing Vocal2Midi vendored runtimes to Vopre device_utils."""
from vopre_sidecar.device_utils import resolve_onnx_providers as _vopre_resolve


def normalize_runtime_device(device: str | None, default: str | None = None) -> str:
    val = str((default if device is None else device) or "auto").strip().lower()
    if val in ("", "auto", "gpu", "cuda", "directml", "dml"):
        return "dml"
    if val == "cpu":
        return "cpu"
    return val


def resolve_onnx_providers(device: str | None = None, *, label: str = "ONNX"):
    del label
    use_gpu = normalize_runtime_device(device) != "cpu"
    providers = _vopre_resolve(use_gpu=use_gpu)
    first = providers[0] if providers else "CPUExecutionProvider"
    fname = first[0] if isinstance(first, tuple) else first
    if "CUDA" in fname:
        return "cuda", providers
    if "Dml" in fname:
        return "dml", providers
    return "cpu", providers

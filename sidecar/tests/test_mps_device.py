"""Apple Silicon (MPS) device choice, simulated: no Mac is needed to run these."""
import pytest

torch = pytest.importorskip("torch")

from vopre_sidecar import config  # noqa: E402


@pytest.fixture
def mac_gpu(monkeypatch):
    """A machine with no CUDA but a working MPS backend."""
    monkeypatch.setattr(torch.cuda, "is_available", lambda: False)
    monkeypatch.setattr(torch.backends.mps, "is_available", lambda: True)


def test_mps_is_chosen_when_there_is_no_cuda(mac_gpu):
    assert config.torch_device(True) == "mps"
    assert config.torch_device(False) == "cpu"
    assert config.detect_compute_device() == (True, "mps")


def test_cuda_still_wins_over_mps(monkeypatch):
    monkeypatch.setattr(torch.cuda, "is_available", lambda: True)
    monkeypatch.setattr(torch.backends.mps, "is_available", lambda: True)
    assert config.torch_device(True) == "cuda"


def test_cpu_only_hides_mps_too(mac_gpu):
    # The separation library and Dettato pick their device themselves, from these checks.
    with config.compute_device_context(False):
        assert not torch.backends.mps.is_available()
        assert config.torch_device(True) == "cpu"
    assert torch.backends.mps.is_available()


def test_clear_memory_empties_the_mps_cache(mac_gpu, monkeypatch):
    calls = []
    monkeypatch.setattr(torch.mps, "empty_cache", lambda: calls.append(1))
    config.clear_memory()
    assert calls == [1]

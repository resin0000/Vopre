"""Tests for MMO mixing export and mode-selective model requirements."""

import numpy as np
import soundfile as sf

from vopre_sidecar import models
from vopre_sidecar.mmo_export import mix_mmo_audio


def test_mix_mmo_audio_scales_backing_and_prevents_clipping(tmp_path):
    sr = 22050
    t = np.arange(int(0.5 * sr), dtype=np.float32) / sr
    inst = np.stack([0.6 * np.sin(2 * np.pi * 220 * t), 0.6 * np.sin(2 * np.pi * 220 * t)], axis=1)
    backing = np.stack([0.5 * np.sin(2 * np.pi * 440 * t), 0.2 * np.sin(2 * np.pi * 440 * t)], axis=1)

    inst_wav = tmp_path / "inst.wav"
    back_wav = tmp_path / "back.wav"
    out_wav = tmp_path / "song_MMO.wav"
    sf.write(inst_wav, inst, sr, subtype="PCM_24")
    sf.write(back_wav, backing, sr, subtype="PCM_24")

    mix_mmo_audio(str(inst_wav), str(back_wav), str(out_wav), backing_gain_db=6.0, audio_format="wav")
    assert out_wav.exists()
    mixed, out_sr = sf.read(out_wav, dtype="float32", always_2d=True)
    assert out_sr == sr
    assert mixed.shape == inst.shape
    assert float(np.max(np.abs(mixed))) <= 0.991


def test_models_required_for_mmo_and_selective_midi():
    mmo_reqs = models.required("fast", "small", dereverb="UVR-DeEcho-DeReverb.pth", mode="mmo")
    assert "Kim_Vocal_2.onnx" in mmo_reqs
    assert "UVR_MDXNET_KARA_2.onnx" in mmo_reqs
    assert models.SEPARATOR_LISTS in mmo_reqs
    assert "game:small" not in mmo_reqs
    assert "beat_this" not in mmo_reqs
    assert "dettato" not in mmo_reqs
    assert "UVR-DeEcho-DeReverb.pth" not in mmo_reqs

    stems_only = models.required("fast", "small", dereverb="UVR-DeEcho-DeReverb.pth", mode="separate", run_main_midi=False, run_backing_midi=False)
    assert stems_only == mmo_reqs + ["beat_this"]  # the tempo is written without MIDI too

    main_only = models.required("fast", "small", dereverb="UVR-DeEcho-DeReverb.pth", mode="separate", run_main_midi=True, run_backing_midi=False)
    assert "game:small" in main_only
    assert "UVR-DeEcho-DeReverb.pth" in main_only
    assert "beat_this" in main_only
    assert "dettato" not in main_only

    back_only = models.required("fast", "small", dereverb="UVR-DeEcho-DeReverb.pth", mode="separate", run_main_midi=False, run_backing_midi=True)
    assert "game:small" not in back_only
    assert "UVR-DeEcho-DeReverb.pth" not in back_only
    assert "dettato" in back_only
    assert "beat_this" in back_only

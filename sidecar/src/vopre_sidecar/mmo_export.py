"""Music Minus One (MMO) export: mix Instrumental + Backing Vocal into one file."""

import os
import subprocess

import numpy as np
import soundfile as sf


def mix_mmo_audio(inst_wav, backing_wav, out_path, backing_gain_db=0.0, audio_format="wav"):
    """
    Mix `inst_wav` and `backing_wav` (scaled by `backing_gain_db`) into `out_path`.
    Only writes the single MMO file (`wav`, `flac`, or `mp3`), never touching Main Vocal.
    """
    inst, sr_i = sf.read(inst_wav, dtype="float32", always_2d=True)
    backing, sr_b = sf.read(backing_wav, dtype="float32", always_2d=True)
    if sr_i != sr_b:
        raise ValueError(f"sample rate mismatch: inst={sr_i}, backing={sr_b}")

    n_frames = max(len(inst), len(backing))
    n_ch = max(inst.shape[1], backing.shape[1])

    def _fit(arr):
        if arr.shape[1] == 1 and n_ch == 2:
            arr = np.repeat(arr, 2, axis=1)
        if len(arr) < n_frames:
            arr = np.pad(arr, ((0, n_frames - len(arr)), (0, 0)))
        return arr[:n_frames, :n_ch]

    gain = float(10.0 ** (float(backing_gain_db) / 20.0))
    mixed = _fit(inst) + gain * _fit(backing)
    peak = float(np.max(np.abs(mixed))) if mixed.size else 0.0
    if peak > 0.99:
        mixed = mixed * (0.99 / peak)

    os.makedirs(os.path.dirname(os.path.abspath(out_path)), exist_ok=True)
    fmt = str(audio_format or "wav").strip().lower()
    if fmt == "flac":
        sf.write(out_path, mixed, sr_i, format="FLAC", subtype="PCM_24")
    elif fmt == "mp3":
        tmp_wav = out_path + ".tmp.wav"
        sf.write(tmp_wav, mixed, sr_i, subtype="PCM_24")
        try:
            subprocess.run(
                ["ffmpeg", "-y", "-i", tmp_wav, "-codec:a", "libmp3lame", "-b:a", "320k", out_path],
                check=True,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.PIPE,
            )
        finally:
            if os.path.exists(tmp_wav):
                os.remove(tmp_wav)
    else:
        sf.write(out_path, mixed, sr_i, subtype="PCM_24")
    return out_path

"""
Stem Fission v1 Small（Meta）：自訂模式可選的第一步（人聲）模型，不是 audio-separator 的架構。

use_stem_fission() 讓 Separator 遇到它時改用 stem_fission_vendor 的推論程式，其他模型照舊。
只在 NVIDIA 顯卡上快；Mac、AMD 和沒有顯卡的電腦都用 CPU 跑。
"""

import os

import soundfile as sf
import torch

from .local_models import LOCAL_SEPARATORS, STEM_FISSION_MODEL
from .stem_fission_vendor.pipeline import StemSeparator


def _dtype():
    """舊的 NVIDIA 顯卡沒有 bfloat16，改用 float32（顯示記憶體用量約兩倍）。"""
    if torch.cuda.is_available() and not torch.cuda.is_bf16_supported(including_emulation=False):
        return torch.float32
    return None


def use_stem_fission(separator) -> None:
    load_listed = separator.load_model
    separate_listed = separator.separate
    loaded = None

    def load_model(model_filename):
        nonlocal loaded
        if model_filename != STEM_FISSION_MODEL:
            loaded = None
            return load_listed(model_filename=model_filename)
        for file in LOCAL_SEPARATORS[STEM_FISSION_MODEL].files:
            separator.download_file_if_not_exists(file.url, os.path.join(separator.model_file_dir, file.name))
        loaded = StemSeparator.from_pretrained(
            "v1-Small", stems=["vocals"], dtype=_dtype(), weights_dir=separator.model_file_dir,
        )

    def separate(path, *args, **kwargs):
        if loaded is not None:
            return _separate(loaded, path, separator.output_dir)
        return separate_listed(path, *args, **kwargs)

    separator.load_model = load_model
    separator.separate = separate


def _separate(model, path, output_dir):
    """寫出人聲與伴奏（原曲減人聲），檔名格式和 audio-separator 一樣。"""
    audio, rate = sf.read(path, dtype="float32", always_2d=True)
    mixture = torch.from_numpy(audio.T.copy())
    vocals = model.separate(mixture, rate)["vocals"]
    base = os.path.splitext(os.path.basename(path))[0]
    files = []
    for stem, samples in (("Vocals", vocals), ("Instrumental", mixture - vocals)):
        name = f"{base}_({stem})_stem-fission.wav"
        sf.write(os.path.join(output_dir, name), samples.numpy().T, rate, subtype="FLOAT")
        files.append(name)
    return files

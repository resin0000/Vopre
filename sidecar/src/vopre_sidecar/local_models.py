"""
audio-separator 清單裡沒有、由 Vopre 自己列的分離模型。

模型目錄（models.py）把它們和清單裡的模型放在一起讓 app 下載；分離時（audio_sep.py）
use_local_models() 讓 Separator 認得它們。要加一個模型，只需要在 LOCAL_SEPARATORS 加一筆。
"""

import os
from contextlib import contextmanager
from dataclasses import dataclass
from functools import partial


@dataclass(frozen=True)
class ModelFile:
    name: str  # models 資料夾裡的檔名
    url: str
    size: int
    sha256: str


@dataclass(frozen=True)
class LocalModel:
    name: str  # 介面上顯示的名字
    checkpoint: ModelFile
    config: ModelFile  # MDXC 的 yaml；Stem Fission 是第二個權重檔
    stems: tuple[str, ...]
    arch: str = "MDXC"
    mask_mlp_factor: int | None = None  # 見 model_fixes()

    @property
    def files(self) -> tuple[ModelFile, ModelFile]:
        return (self.checkpoint, self.config)


def _huggingface(repo: str, revision: str, path: str, size: int, sha256: str) -> ModelFile:
    """固定版本的網址：作者之後換檔也不會影響已發布的 Vopre。"""
    url = f"https://huggingface.co/{repo}/resolve/{revision}/{path}"
    return ModelFile(path.rsplit("/", 1)[-1], url, size, sha256)


_LEAP = ("pcunwa/BS-Roformer-Leap", "4e47d6662ae82eaa8b4ac4329fe66099a843b48e")
LEAP_XE_VOCAL_MODEL = "bs_leap_xe_voc.ckpt"
_STEM_FISSION = ("facebook/stem-fission", "42d524af9997186360cc6a5dcc227c6100ac178a")
STEM_FISSION_MODEL = "stem-fission-v1-Small-separator-967e9642.pt"  # 由 stem_fission.py 載入
DUET_SINGERS_MODEL = "model_mel_band_roformer_ep_0_sdr_7.9319_fixed.ckpt"
_DUET = ("DryPaintMan/MelBandRoformer-Duet", "58e21d0ed2feff6597cede25a9c05ac9f1122424")

LOCAL_SEPARATORS = {
    LEAP_XE_VOCAL_MODEL: LocalModel(
        name="BS Roformer | Vocals Leap Xe by pcunwa",
        checkpoint=_huggingface(
            *_LEAP,
            "Xe/bs_leap_xe_voc.ckpt",
            267796851,
            "b739c1d2d87a81cd3dd3844ed9ad0bd678708c7a0a761a03a1aaff9af79a096d",
        ),
        config=_huggingface(
            *_LEAP,
            "Xe/leap_xe_config_voc.yaml",
            2190,
            "d3cb8c84be2e9bcbc64c1086e2256dc097ab5addebc5ce507818e90ff8cbdc25",
        ),
        stems=("vocals", "other"),
    ),
    STEM_FISSION_MODEL: LocalModel(
        name="Stem Fission v1 Small by Meta",
        checkpoint=_huggingface(
            *_STEM_FISSION,
            STEM_FISSION_MODEL,
            161745483,
            "967e9642af28005e741453542be00846cccb0dbd58bff67c0164514f60ebcef3",
        ),
        config=_huggingface(
            *_STEM_FISSION,
            "stem-fission-v1-Small-encoder-da2aaa09.pt",
            1612655987,
            "da2aaa09c546e89a4cb7329797e0dc8c7430befb42652e62fe184f6b71b3ceee",
        ),
        stems=("vocals", "instrumental"),
        arch="Stem Fission",
    ),
    DUET_SINGERS_MODEL: LocalModel(
        name="MelBand Roformer | Duet by DryPaintMan",
        checkpoint=_huggingface(
            *_DUET,
            DUET_SINGERS_MODEL,
            630204333,
            "9ae8ae1a7d2fab0a7c405fee27ac8332702a31d689de58c9fb6f63b30410832b",
        ),
        config=_huggingface(
            *_DUET,
            "config_mel_band_roformer_duet_dual-mlp2.yaml",
            2507,
            "2fefd09d2a37ae91abac5c95ef1aff03887493f7399031f5a8999c237d8b55a9",
        ),
        stems=("singer_1", "singer_2"),
        mask_mlp_factor=2,
    ),
}


@contextmanager
def model_fixes(model_filename):
    """
    載入模型時要套的修正。audio-separator 建 MelBand RoFormer 時沒把 yaml 的 mlp_expansion_factor
    傳給 MaskEstimator（固定用 4），用別的倍數訓練的模型要在 load_model() 期間補上。
    """
    model = LOCAL_SEPARATORS.get(model_filename)
    if model is None or model.mask_mlp_factor is None:
        yield
        return
    from audio_separator.separator.uvr_lib_v5.roformer import mel_band_roformer

    original = mel_band_roformer.MaskEstimator
    mel_band_roformer.MaskEstimator = partial(original, mlp_expansion_factor=model.mask_mlp_factor)
    try:
        yield
    finally:
        mel_band_roformer.MaskEstimator = original


def use_local_models(separator) -> None:
    """
    讓這個 Separator 能載入 LOCAL_SEPARATORS 的模型，其他模型照原本的清單找。
    缺檔時跟清單裡的模型一樣走 separator.download_file_if_not_exists。
    """
    listed = separator.download_model_files

    def download_model_files(model_filename):
        model = LOCAL_SEPARATORS.get(model_filename)
        if model is None:
            return listed(model_filename)
        for file in model.files:
            separator.download_file_if_not_exists(file.url, os.path.join(separator.model_file_dir, file.name))
        path = os.path.join(separator.model_file_dir, model.checkpoint.name)
        return model_filename, model.arch, model.name, path, model.config.name

    separator.download_model_files = download_model_files

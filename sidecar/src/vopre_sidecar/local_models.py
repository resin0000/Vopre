"""
audio-separator 清單裡沒有、由 Vopre 自己列的分離模型。

模型目錄（models.py）把它們和清單裡的模型放在一起讓 app 下載；分離時（audio_sep.py）
use_local_models() 讓 Separator 認得它們。要加一個模型，只需要在 LOCAL_SEPARATORS 加一筆。
"""

import os
from dataclasses import dataclass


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
}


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

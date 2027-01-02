# Copyright (c) Meta Platforms, Inc. and affiliates.
#
# This source code is licensed under the MIT license found in the
# LICENSE file in the root directory of this source tree.

"""The released models and their weights."""

from dataclasses import dataclass
from pathlib import Path
from typing import TypeVar

import torch
from torch import nn

from .encoder import EncoderConfig
from .separator import SeparatorConfig

Module = TypeVar("Module", bound=nn.Module)


@dataclass(frozen=True)
class Model:
    """A released model.

    Attributes:
        stems: Names of the stems, in the order they are returned.
        encoder: Configuration of the audio encoder.
        encoder_weights: Checkpoint of the audio encoder.
        separator: Configuration shared by the model's separators.
        separator_weights: Checkpoint of each separator, keyed by its output stems in order.
        residual: Stem computed as the input minus every separated stem, if any.
        extend_edges: Whether songs are extended by reflection beyond both ends.
        default_quality: Quality setting used unless another one is chosen.
    """

    stems: tuple[str, ...]
    encoder: EncoderConfig
    encoder_weights: str
    separator: SeparatorConfig
    separator_weights: dict[tuple[str, ...], str]
    residual: str | None = None
    extend_edges: bool = True
    default_quality: str = "highest"


MODELS = {
    "v1-Small": Model(
        stems=("vocals", "drums", "bass", "other"),
        encoder=EncoderConfig(dim=1024, depth=24),
        encoder_weights="stem-fission-v1-Small-encoder-da2aaa09.pt",
        separator=SeparatorConfig(
            stems=4,
            dim=384,
            heads=6,
            bands=128,
            spectral_dim=128,
            spectral_heads=4,
            feature_layers=25,
            strides=(1, 2, 4, 8, 8, 4, 2, 1),
            conv_kernel=9,
            value_gain=True,
        ),
        separator_weights={
            ("drums", "bass", "other", "vocals"): "stem-fission-v1-Small-separator-967e9642.pt",
        },
        default_quality="medium",
    ),
}


def load_pretrained(
    module: type[Module],
    config: EncoderConfig | SeparatorConfig,
    weights: str,
    *,
    device: torch.device,
    dtype: torch.dtype,
    weights_dir: str | Path,
) -> Module:
    """Builds ``module(config)`` with the released weights in ``weights_dir``."""
    state = torch.load(Path(weights_dir) / weights, map_location="cpu", weights_only=True)
    with torch.device("meta"):
        model = module(config)
    model.load_state_dict({name: tensor.to(device, dtype) for name, tensor in state.items()}, assign=True)
    return model.eval().requires_grad_(False)

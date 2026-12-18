"""Export PyTorch TiFA checkpoint (TIFA-1.0.zip) into ONNX graphs expected by TifaModel.

Adapted from openvpi/TIFA (MIT License) without lightning/onnxslim dependencies.
"""
from __future__ import annotations

import json
import os
import shutil

import onnx
import torch
from torch import nn
import yaml

from .context import export_mode
from .functional import cross_cosine_similarity
from .jebf import JEBFBackbone
from .mel import StretchableMelSpectrogram
from .path_traversal import materialize_paths
from .rope import SingleRoPosEmb
from .scoring import prepare_scoring, score_fragments


def _fold_static_ranks(model: onnx.ModelProto) -> onnx.ModelProto:
    """Fold Size(Shape(x)) nodes for known tensor ranks."""
    model = onnx.shape_inference.infer_shapes(model)
    values = [*model.graph.input, *model.graph.value_info, *model.graph.output]
    ranks = {
        value.name: len(value.type.tensor_type.shape.dim)
        for value in values
        if value.type.HasField("tensor_type") and value.type.tensor_type.HasField("shape")
    }
    producers = {name: node for node in model.graph.node for name in node.output}
    for node in model.graph.node:
        if node.op_type != "Size" or node.domain not in ("", "ai.onnx"):
            continue
        shape = producers.get(node.input[0])
        if (
            shape is None
            or shape.op_type != "Shape"
            or shape.attribute
            or shape.domain not in ("", "ai.onnx")
        ):
            continue
        rank = ranks.get(shape.input[0])
        if rank is None:
            continue
        node.CopyFrom(
            onnx.helper.make_node(
                "Constant",
                [],
                list(node.output),
                name=node.name,
                value=onnx.helper.make_tensor("rank", onnx.TensorProto.INT64, [], [rank]),
            )
        )
    return model


class _ForcedAlignmentHolder(nn.Module):
    def __init__(self, mcfg: dict):
        super().__init__()
        arch = mcfg.get("arch")
        if arch != "ForcedAlignmentModel":
            raise ValueError(f"Unsupported TiFA model arch: {arch}")
        backbone_cfg = mcfg["backbone"]
        cls_name = str(backbone_cfg.get("cls", ""))
        if cls_name != "modules.backbones.jebf.JEBFBackbone":
            raise ValueError(f"Unsupported TiFA backbone: {cls_name}")
        vocab_size = int(mcfg["max_vocab_size"])
        self.max_vocab_size = vocab_size
        self.token_embedding = nn.Embedding(vocab_size, int(mcfg["embedding_dim"]), padding_idx=0)
        self.backbone = JEBFBackbone(
            int(mcfg["in_dim"]),
            int(mcfg["embedding_dim"]),
            int(mcfg["out_dim"]) + vocab_size,
            int(mcfg["out_dim"]) + vocab_size,
            **backbone_cfg.get("kwargs", {}),
        )

    def forward(self, spectrogram, tokens, t_mask, n_mask):
        token = self.token_embedding(tokens)
        x_out, token_out = self.backbone(spectrogram, token, t_mask, n_mask)
        frame_features = x_out[..., :-self.max_vocab_size]
        frame_logits = x_out[..., -self.max_vocab_size:]
        token_features = token_out[..., :-self.max_vocab_size]
        token_logits = token_out[..., -self.max_vocab_size:]
        return frame_features, frame_logits, token_features, token_logits


class _InferenceHolder(nn.Module):
    def __init__(self, mcfg: dict, fcfg: dict):
        super().__init__()
        spec_cfg = fcfg["spectrogram"]
        self.timestep = float(fcfg["hop_size"]) / float(fcfg["audio_sample_rate"])
        self.spec_fn = StretchableMelSpectrogram(
            sample_rate=int(fcfg["audio_sample_rate"]),
            n_mels=int(spec_cfg["num_bins"]),
            n_fft=int(fcfg["fft_size"]),
            win_length=int(fcfg["win_size"]),
            hop_length=int(fcfg["hop_size"]),
            fmin=float(spec_cfg["fmin"]),
            fmax=float(spec_cfg["fmax"]),
        )
        self.model = _ForcedAlignmentHolder(mcfg)


class _SpectrogramGraph(nn.Module):
    def __init__(self, spec_fn: StretchableMelSpectrogram, timestep: float):
        super().__init__()
        self.spec_fn = spec_fn
        self.timestep = timestep

    def forward(self, waveform, duration):
        features = self.spec_fn(waveform).transpose(1, 2)
        lengths = (duration / self.timestep).round().long()
        positions = torch.arange(features.shape[1], device=duration.device)
        return features, positions.unsqueeze(0) < lengths.unsqueeze(1)


class _ModelGraph(nn.Module):
    def __init__(self, model: _ForcedAlignmentHolder):
        super().__init__()
        self.model = model

    def forward(self, spectrogram, tokens, maskT, maskN):
        frame_features, _, token_features, logits = self.model(spectrogram, tokens, maskT, maskN)
        return cross_cosine_similarity(frame_features, token_features), logits


class _PrepareGraph(nn.Module):
    def forward(self, paths, words, candidates, grouped):
        local = prepare_scoring(paths, words, candidates, unit="levenshtein")
        whole_word = prepare_scoring(paths, words, candidates, unit="word")
        return tuple(torch.where(grouped, wv, lv) for lv, wv in zip(local, whole_word))


class _ScoreGraph(nn.Module):
    def forward(self, logits, paths, words, segments, mapping):
        return score_fragments(logits.float().log_softmax(-1), paths, words, segments, mapping)


class _SelectGraph(nn.Module):
    def forward(self, paths, words, groups, choices):
        best_tokens, best_words, best_groups = materialize_paths(paths, words, groups, choices)
        return best_tokens, best_words, best_groups, best_tokens != 0


def _export_graph(save_dir: str, name: str, module: nn.Module, args, inputs, outputs, axes) -> None:
    path = os.path.join(save_dir, f"{name}.onnx")
    torch.onnx.export(
        module.eval(),
        args,
        path,
        input_names=inputs,
        output_names=outputs,
        dynamic_axes=axes,
        opset_version=18,
        dynamo=False,
    )
    graph = _fold_static_ranks(onnx.load(path))
    onnx.checker.check_model(graph)
    onnx.save(graph, path)


def export_tifa_pt_to_onnx(src_dir: str, save_dir: str, remove_pt: bool = True) -> None:
    """Convert an extracted TIFA PyTorch bundle into the ONNX bundle layout.

    Copies ``vocabulary.json``, ``dictionaries/``, and ``assets/`` alongside
    ``config.json`` and the five ONNX graphs (spectrogram, model, prepare, score, select).
    """
    with open(os.path.join(src_dir, "config.yaml"), encoding="utf-8") as f:
        cfg = yaml.safe_load(f)

    mcfg = cfg["model"]
    fcfg = cfg["inference"]["features"]
    vocab_size = int(mcfg["max_vocab_size"])
    sample_rate = int(fcfg["audio_sample_rate"])
    num_mels = int(fcfg["spectrogram"]["num_bins"])

    holder = _InferenceHolder(mcfg, fcfg)
    ckpt_path = os.path.join(src_dir, "model.pt")
    try:
        ckpt = torch.load(ckpt_path, map_location="cpu", weights_only=True)
    except Exception:
        ckpt = torch.load(ckpt_path, map_location="cpu", weights_only=False)
    state_dict = ckpt.get("state_dict") if isinstance(ckpt, dict) else None
    if not state_dict:
        raise RuntimeError(f"TiFA checkpoint 缺少 state_dict：{ckpt_path}")
    holder.load_state_dict(state_dict, strict=True)
    holder.requires_grad_(False).eval()
    for mod in holder.modules():
        if isinstance(mod, SingleRoPosEmb):
            mod.use_cache = False

    os.makedirs(save_dir, exist_ok=True)
    B, T, N, W = 2, 32, 6, 2
    features = torch.randn(B, T, num_mels)
    tokens = torch.tensor([[3, 4, 5, 6, 0, 0], [4, 5, 6, 3, 4, 5]])
    mask_t = torch.arange(T).unsqueeze(0) < torch.tensor([T, T - 7]).unsqueeze(1)
    mask_n = tokens != 0
    paths = torch.tensor([[[3, 4], [5, 0], [6, 6], [3, 0], [4, 0], [0, 0]]]).expand(B, -1, -1).clone()
    words = torch.tensor([[1, 1, 1, 2, 2, 0]]).expand(B, -1).clone()
    candidates = torch.tensor([[[True, True], [True, False]]]).expand(B, -1, -1).clone()
    groups = (paths != 0).long()
    grid_axes = {"paths": {0: "B", 1: "P", 2: "C"}, "words": {0: "B", 1: "P"}}
    cand_axes = {"candidates": {0: "B", 1: "W", 2: "C"}}

    with torch.no_grad(), export_mode():
        _export_graph(
            save_dir,
            "spectrogram",
            _SpectrogramGraph(holder.spec_fn, holder.timestep),
            (torch.randn(2, sample_rate // 5) * 0.01, torch.tensor([0.2, 0.15])),
            ["waveform", "duration"],
            ["spectrogram", "maskT"],
            {"waveform": {0: "B", 1: "L"}, "duration": {0: "B"}, "spectrogram": {0: "B", 1: "T"}, "maskT": {0: "B", 1: "T"}},
        )
        _export_graph(
            save_dir,
            "model",
            _ModelGraph(holder.model),
            (features, tokens, mask_t, mask_n),
            ["spectrogram", "tokens", "maskT", "maskN"],
            ["similarities", "logits"],
            {
                "spectrogram": {0: "B", 1: "T"},
                "maskT": {0: "B", 1: "T"},
                "tokens": {0: "B", 1: "N"},
                "maskN": {0: "B", 1: "N"},
                "logits": {0: "B", 1: "N"},
                "similarities": {0: "B", 1: "T", 2: "N"},
            },
        )
        _export_graph(
            save_dir,
            "prepare",
            _PrepareGraph(),
            (paths, words, candidates, torch.tensor(False)),
            ["paths", "words", "candidates", "grouped"],
            ["tokens", "segments", "mapping"],
            {**grid_axes, **cand_axes, "tokens": {0: "B", 1: "P"}, "segments": {0: "B", 1: "P"}, "mapping": {0: "B", 1: "P"}},
        )
        _, segments, mapping = prepare_scoring(paths, words, candidates)
        _export_graph(
            save_dir,
            "score",
            _ScoreGraph(),
            (torch.randn(B, N, vocab_size), paths, words, segments, mapping),
            ["logits", "paths", "words", "segments", "mapping"],
            ["descriptors", "lengths", "costs", "tails", "capacity"],
            {
                **grid_axes,
                "logits": {0: "B", 1: "P"},
                "segments": {0: "B", 1: "P"},
                "mapping": {0: "B", 1: "P"},
                "descriptors": {0: "B", 1: "P1"},
                "lengths": {0: "B", 1: "P1", 2: "C"},
                "costs": {0: "B", 1: "P1", 2: "C", 3: "P1"},
                "tails": {0: "B", 1: "P1", 2: "P1"},
                "capacity": {0: "B", 1: "P1"},
            },
        )
        _export_graph(
            save_dir,
            "select",
            _SelectGraph(),
            (paths, words, groups, torch.ones(B, W, dtype=torch.long)),
            ["paths", "words", "groups", "choices"],
            ["best_tokens", "best_words", "best_groups", "maskN"],
            {
                **grid_axes,
                "groups": grid_axes["paths"],
                "choices": {0: "B", 1: "W"},
                "best_tokens": {0: "B", 1: "P"},
                "best_words": {0: "B", 1: "P"},
                "best_groups": {0: "B", 1: "P"},
                "maskN": {0: "B", 1: "P"},
            },
        )

    config_json = {
        "samplerate": sample_rate,
        "timestep": holder.timestep,
        "hop_size": int(fcfg["hop_size"]),
        "fft_size": int(fcfg["fft_size"]),
        "win_size": int(fcfg["win_size"]),
        "num_mels": num_mels,
        "vocab_size": vocab_size,
    }
    with open(os.path.join(save_dir, "config.json"), "w", encoding="utf-8") as f:
        json.dump(config_json, f, ensure_ascii=False, indent=4)

    src_real = os.path.realpath(src_dir)
    save_real = os.path.realpath(save_dir)
    if src_real != save_real:
        shutil.copy2(os.path.join(src_dir, "vocabulary.json"), os.path.join(save_dir, "vocabulary.json"))
        for subdir in ("dictionaries", "assets"):
            s_sub = os.path.join(src_dir, subdir)
            d_sub = os.path.join(save_dir, subdir)
            if os.path.isdir(s_sub):
                if os.path.exists(d_sub):
                    shutil.rmtree(d_sub, ignore_errors=True)
                shutil.copytree(s_sub, d_sub)
    elif remove_pt:
        for stale in ("model.pt", "config.yaml"):
            sp = os.path.join(save_dir, stale)
            if os.path.isfile(sp):
                os.remove(sp)

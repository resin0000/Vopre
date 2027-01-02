"""Stem Fission：下載清單、缺檔時不下載，和輸出檔。模型本身不在這裡跑。"""

import numpy as np
import pytest
import soundfile as sf
import torch

from vopre_sidecar import audio_sep, models, progress, stem_fission
from vopre_sidecar.local_models import STEM_FISSION_MODEL
from vopre_sidecar.stem_fission_vendor import pipeline
from vopre_sidecar.stem_fission_vendor.models import MODELS


def test_it_can_be_chosen_as_the_vocal_step_but_is_no_preset(models_dir):
    catalog = models.catalog(allow_network=False)
    assert catalog["separators"][STEM_FISSION_MODEL]["steps"] == ["vocals"]
    assert STEM_FISSION_MODEL not in models.separator_models()
    spec = MODELS["v1-Small"]
    needed = {spec.encoder_weights, *spec.separator_weights.values()}
    assert {f["path"] for f in catalog["models"][STEM_FISSION_MODEL]["files"]} == needed


def test_missing_weights_are_not_downloaded(models_dir, tmp_path):
    sep = audio_sep._separator(output_dir=str(tmp_path))
    with pytest.raises(audio_sep.ModelFileMissing):
        sep.load_model(model_filename=STEM_FISSION_MODEL)


def test_outputs_are_the_two_stems_the_first_step_expects(tmp_path):
    song = np.random.default_rng(0).uniform(-0.5, 0.5, (4410, 2)).astype("float32")
    sf.write(tmp_path / "song.wav", song, 44100, subtype="FLOAT")

    class Half:
        def separate(self, mixture, rate):
            return {"vocals": mixture / 2}

    files = stem_fission._separate(Half(), str(tmp_path / "song.wav"), str(tmp_path))
    vocals, rest = audio_sep._pick_output(files, str(tmp_path), "vocals", STEM_FISSION_MODEL)
    total = sf.read(vocals)[0] + sf.read(rest)[0]
    np.testing.assert_allclose(total, song, atol=1e-6)


def test_chunks_are_reported_as_progress():
    seen = []

    class Fake(pipeline.StemSeparator):
        device = torch.device("cpu")

        def _separate_chunk(self, chunk):
            return chunk.unsqueeze(0)

    model = Fake(None, {("vocals",): None}, ["vocals"])
    with progress.separator_progress(seen.append):
        model.separate(torch.rand(2, 44100 * 20), 44100)
    assert seen[-1] == 1.0 and len(seen) > 2


def test_reloading_another_model_restores_original_separate(tmp_path, monkeypatch):
    calls = []

    class FakeSeparator:
        model_file_dir = str(tmp_path)
        output_dir = str(tmp_path)

        def download_file_if_not_exists(self, url, path):
            pass

        def load_model(self, model_filename):
            calls.append(("load", model_filename))

        def separate(self, path):
            calls.append(("separate_orig", path))
            return ["orig.wav"]

    sep = FakeSeparator()
    stem_fission.use_stem_fission(sep)
    monkeypatch.setattr(stem_fission.StemSeparator, "from_pretrained", classmethod(lambda cls, *a, **kw: "sf_model"))
    monkeypatch.setattr(stem_fission, "_separate", lambda model, path, out: calls.append(("separate_sf", model, path)) or ["sf.wav"])

    sep.load_model(STEM_FISSION_MODEL)
    assert sep.separate("a.wav") == ["sf.wav"]
    sep.load_model("Kim_Vocal_2.onnx")
    assert sep.separate("b.wav") == ["orig.wav"]
    assert calls == [
        ("separate_sf", "sf_model", "a.wav"),
        ("load", "Kim_Vocal_2.onnx"),
        ("separate_orig", "b.wav"),
    ]

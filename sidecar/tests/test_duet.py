"""對唱分離：快取、輸出檔的時間軸、各自轉 MIDI，和模型清單。模型本身不在這裡跑。"""

import numpy as np
import soundfile as sf

from vopre_sidecar import config, duet, local_models, models, preview, reaper_export, song_cache
from vopre_sidecar.progress import StepProgress

RATE = 44100


def _wav(path, seconds, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    sf.write(str(path), np.full((int(RATE * seconds), 2), value, dtype="float32"), RATE, subtype="PCM_24")


def _cached_duet(tmp_path, monkeypatch, mode="male_female"):
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(tmp_path / "cache"))
    paths = song_cache.SongPaths("song", base_dir=str(tmp_path / "out"))
    for raw in paths.raw_duet:
        _wav(tmp_path / raw, 1.0, 0.1)
    song_cache.save_meta(paths, {"source_id": "id", "duet": mode})
    return paths


def test_outputs_get_the_lead_in_of_the_other_stems(tmp_path, monkeypatch):
    paths = _cached_duet(tmp_path, monkeypatch)
    duet.write_duet_outputs(paths, "id", 0.5, "male_female")
    for out in paths.duet_outputs("male_female"):
        assert sf.info(out).duration == 1.5
    marker = song_cache.load_marker(paths)
    assert (marker["duet"], marker["duet_lead_in_sec"]) == ("male_female", 0.5)


def test_a_redo_rewrites_the_files_already_in_the_folder(tmp_path, monkeypatch):
    paths = _cached_duet(tmp_path, monkeypatch)
    duet.write_duet_outputs(paths, "id", 0.0, "male_female")
    duet.write_duet_outputs(paths, "id", 1.0, None)
    assert sf.info(paths.duet_outputs("male_female")[0]).duration == 2.0


def test_nothing_is_written_when_not_asked_for(tmp_path, monkeypatch):
    paths = _cached_duet(tmp_path, monkeypatch)
    duet.write_duet_outputs(paths, "id", 0.0, None)
    assert not any((tmp_path / "out" / "song").glob("09_*"))


def test_new_separation_forgets_the_old_duet_in_the_marker(tmp_path, monkeypatch):
    paths = _cached_duet(tmp_path, monkeypatch)
    duet.write_duet_outputs(paths, "id", 0.0, "male_female")
    song_cache.save_meta(paths, {"source_id": "id"})  # 重新分離時 meta 會重寫
    duet.write_duet_outputs(paths, "id", 0.0, None)
    assert "duet" not in song_cache.load_marker(paths)


def test_total_vocals_is_main_plus_backing(tmp_path, monkeypatch):
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(tmp_path / "cache"))
    paths = song_cache.SongPaths("song", base_dir=str(tmp_path / "out"))
    _wav(tmp_path / paths.raw_main_target, 0.1, 0.25)
    _wav(tmp_path / paths.raw_backing_target, 0.1, 0.5)
    duet._total_vocals(paths, str(tmp_path / "vocals.wav"))
    total, _ = sf.read(str(tmp_path / "vocals.wav"))
    np.testing.assert_allclose(total, 0.75, atol=1e-6)


def test_duet_models_are_needed_only_when_asked_for():
    for mode, model in config.DUET_MODELS.items():
        assert model in models.required("fast", "small", duet=mode)
        assert model not in models.required("fast", "small")
        assert model not in models.required("fast", "small", mode="mmo", duet=mode)


def test_every_duet_mode_has_file_names_and_singer_tags():
    assert set(config.DUET_MODELS) == set(duet._SINGER_TAGS) == set(song_cache.DUET_FILENAMES)


def test_model_fix_is_undone_after_loading():
    from audio_separator.separator.uvr_lib_v5.roformer import mel_band_roformer

    original = mel_band_roformer.MaskEstimator
    with local_models.model_fixes(local_models.DUET_SINGERS_MODEL):
        assert mel_band_roformer.MaskEstimator.keywords == {"mlp_expansion_factor": 2}
    assert mel_band_roformer.MaskEstimator is original


def test_the_player_lists_duet_stems_only_on_the_same_timeline(tmp_path, monkeypatch):
    paths = _cached_duet(tmp_path, monkeypatch)
    duet.write_duet_outputs(paths, "id", 0.5, "male_female")
    kinds = [track["kind"] for track in preview.stem_tracks(paths, 0.5)]
    assert kinds == ["male_lead", "male_harmony", "female_lead", "female_harmony"]
    assert preview.stem_tracks(paths, 0.0) == []


def test_duet_tracks_are_muted_in_the_project(tmp_path):
    for name in ("main", "male"):
        _wav(tmp_path / f"{name}.wav", 0.1, 0.1)
    tracks = [(name, str(tmp_path / f"{name}.wav"), "#000000") for name in ("main", "male")]
    out = tmp_path / "song.rpp"
    reaper_export.export_reaper_rpp("song", str(out), tracks, [], 120, muted={"male"})
    text = out.read_text(encoding="utf-8")
    assert text.count("MUTESOLO 1") == 1
    assert text.index("MUTESOLO") > text.index('NAME "male"')


def test_each_singer_gets_lead_and_harmony_midi(tmp_path, monkeypatch):
    paths = _cached_duet(tmp_path, monkeypatch)
    outputs = duet.write_duet_outputs(paths, "id", 0.5, "male_female")
    calls = []

    def lead(source, out_mid, **kwargs):
        calls.append(("lead", source, kwargs["backing_audio_path"], out_mid))

    def harmony(source, out_mid, **kwargs):
        calls.append(("harmony", source, kwargs["main_mid_path"], out_mid))

    monkeypatch.setattr(duet, "transcribe_main_vocal", lead)
    monkeypatch.setattr(duet, "transcribe_backing_vocal", harmony)
    step = StepProgress(None, "main_midi")
    leads = duet.write_duet_lead_midi(paths, outputs, 0.5, str(tmp_path), None, False, step, lambda: None)
    harmonies = duet.write_duet_harmony_midi(outputs, leads, False, lambda: None)

    assert sorted(leads + harmonies) == sorted(paths.duet_midis("male_female"))
    assert calls == [
        ("lead", outputs[0], outputs[1], leads[0]),
        ("lead", outputs[2], outputs[3], leads[1]),
        ("harmony", outputs[1], leads[0], harmonies[0]),
        ("harmony", outputs[3], leads[1], harmonies[1]),
    ]
    assert set(paths.duet_midis("male_female")) <= set(paths.output_files())


def test_dereverbed_singer_leads_get_the_same_lead_in(tmp_path, monkeypatch):
    paths = _cached_duet(tmp_path, monkeypatch)
    outputs = duet.write_duet_outputs(paths, "id", 0.5, "male_female")
    lengths = []
    monkeypatch.setattr(duet, "dereverb_stems_for_midi", lambda wavs, *a, **k: list(wavs))
    monkeypatch.setattr(duet, "transcribe_main_vocal", lambda source, *a, **k: lengths.append(sf.info(source).duration))
    duet.write_duet_lead_midi(
        paths, outputs, 0.5, str(tmp_path), "model", False, StepProgress(None, "main_midi"), lambda: None,
    )
    assert lengths == [1.5, 1.5]

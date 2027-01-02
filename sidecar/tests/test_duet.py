"""對唱分離：快取、輸出檔的時間軸、各自轉 MIDI，和模型清單。模型本身不在這裡跑。"""

import os
import threading
from pathlib import Path

import numpy as np
import pretty_midi
import soundfile as sf

from vopre_sidecar import config, duet, local_models, models, pipeline, preview, reaper_export, song_cache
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
    monkeypatch.setattr(pipeline, "_open_saved_song", lambda options, run, check: paths)
    monkeypatch.setattr(
        pipeline, "_produce_outputs",
        lambda paths, options, run, **_: duet.write_duet_outputs(paths, "id", 1.0, options.duet),
    )
    run = pipeline.JobRun(str(tmp_path), None, threading.Event())
    written = pipeline.run_midi_only_pipeline(pipeline.JobOptions(song_name="song", use_gpu=False), run)
    assert [sf.info(out).duration for out in written] == [2.0] * 4


def test_off_leaves_the_folder_as_it_is(tmp_path, monkeypatch):
    paths = _cached_duet(tmp_path, monkeypatch)
    assert duet.write_duet_outputs(paths, "id", 0.0, None) == []
    assert not os.path.exists(paths.song_dir)

    duet.write_duet_outputs(paths, "id", 0.5, "male_female")
    marker = song_cache.load_marker(paths)
    assert duet.write_duet_outputs(paths, "id", 1.0, None) == []
    assert sf.info(paths.duet_outputs("male_female")[0]).duration == 1.5
    assert song_cache.load_marker(paths) == marker


def test_files_whose_stems_are_gone_are_left_alone(tmp_path, monkeypatch):
    paths = _cached_duet(tmp_path, monkeypatch)
    duet.write_duet_outputs(paths, "id", 0.0, "male_female")
    song_cache.save_meta(paths, {"source_id": "id"})  # 重新分離時 meta 會重寫
    assert duet.write_duet_outputs(paths, "id", 1.0, duet.duet_in_folder(paths)) == []
    assert sf.info(paths.duet_outputs("male_female")[0]).duration == 1.0


def test_switching_mode_removes_the_files_of_the_other_one(tmp_path, monkeypatch):
    paths = _cached_duet(tmp_path, monkeypatch)
    duet.write_duet_outputs(paths, "id", 0.0, "male_female")
    mine = os.path.join(paths.song_dir, "09_my_recording.wav")
    for path in (*paths.duet_midis("male_female"), mine):
        Path(path).write_bytes(b"x")

    song_cache.save_meta(paths, {"source_id": "id", "duet": "singers"})
    written = duet.write_duet_outputs(paths, "id", 0.0, "singers")
    left = {os.path.join(paths.song_dir, name) for name in os.listdir(paths.song_dir)}
    assert left == {*written, mine, paths.marker_path}


def test_stems_of_another_model_are_not_reused(tmp_path, monkeypatch):
    paths = _cached_duet(tmp_path, monkeypatch)
    made = []
    monkeypatch.setattr(duet, "_split_singers", lambda paths, mode, *_: made.append(duet.DUET_MODELS[mode]))
    monkeypatch.setattr(duet, "_split_each", lambda *_: None)
    monkeypatch.setattr(duet, "DUET_MODELS", {"male_female": "a.ckpt"})
    for model in ("a.ckpt", "a.ckpt", "b.ckpt"):
        duet.DUET_MODELS["male_female"] = model
        duet.separate_duet(paths, "male_female", "karaoke.ckpt", str(tmp_path / "temp"), False, None)
    assert made == ["a.ckpt", "b.ckpt"]
    assert not any((tmp_path / "temp").iterdir())  # 中間檔不留到工作結束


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


def test_a_singer_who_never_sings_gets_empty_midi(tmp_path, monkeypatch):
    paths = _cached_duet(tmp_path, monkeypatch)
    for raw in paths.raw_duet[2:]:
        _wav(Path(raw), 1.0, 0.001)  # 只有漏過來的聲音
    outputs = duet.write_duet_outputs(paths, "id", 0.0, "male_female")
    heard = []
    monkeypatch.setattr(duet, "transcribe_main_vocal", lambda source, *_, **__: heard.append(source))
    monkeypatch.setattr(duet, "transcribe_backing_vocal", lambda source, *_, **__: heard.append(source))
    step = StepProgress(None, "main_midi")
    leads = duet.write_duet_lead_midi(
        paths, outputs, 0.0, str(tmp_path), None, False, step, lambda: None, midi_tempo=120,
    )
    harmonies = duet.write_duet_harmony_midi(outputs, leads, False, lambda: None, midi_tempo=120)
    assert heard == outputs[:2]
    assert [pretty_midi.PrettyMIDI(path).instruments for path in (leads[1], harmonies[1])] == [[], []]


def test_a_singer_with_one_short_line_is_still_heard(tmp_path):
    line = np.full((RATE * 10, 2), 0.0005, dtype="float32")
    line[:RATE // 20] = 0.1  # 整首的 0.5%
    sf.write(str(tmp_path / "line.wav"), line, RATE)
    _wav(tmp_path / "lead.wav", 10, 0.3)
    assert not duet._only_bleed(str(tmp_path / "line.wav"), str(tmp_path / "lead.wav"))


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

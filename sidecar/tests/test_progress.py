import importlib

import pytest

from vopre_sidecar import progress as prog


@pytest.fixture
def sent(monkeypatch):
    monkeypatch.setattr(prog, "_MIN_INTERVAL", 0.0)
    calls = []
    return calls, lambda fraction, stage, step=None: calls.append((round(fraction, 4), stage, step))


def test_report_stage_starts_measured_stages_at_zero(sent):
    calls, emit = sent
    prog.report_stage(emit, "sep_vocals")
    prog.report_stage(emit, "beat_grid")
    assert calls == [(0.15, "sep_vocals", 0.0), (0.66, "beat_grid", None)]


def test_step_progress_maps_into_the_stage_span_and_never_goes_back(sent):
    calls, emit = sent
    step = prog.StepProgress(emit, "sep_vocals")
    step(0.5)
    step(0.4)  # backwards: dropped
    step(0.505)  # less than 1 %: dropped
    step(1.0)
    # sep_vocals runs from 0.15 to 0.40 (where sep_karaoke starts)
    assert calls == [(0.275, "sep_vocals", 0.5), (0.4, "sep_vocals", 1.0)]


def test_sub_ranges_share_one_bar(sent):
    calls, emit = sent
    step = prog.StepProgress(emit, "dereverb")
    first, second = step.sub(0.0, 0.5), step.sub(0.5, 1.0)
    first(1.0)
    second(0.0)  # same place as the end of the first: nothing new
    second(0.5)
    assert [c[2] for c in calls] == [0.5, 0.75]


def test_last_stage_ends_at_one(sent):
    calls, emit = sent
    prog.StepProgress(emit, "pack_zip")(1.0)
    assert calls == [(1.0, "pack_zip", 1.0)]


def test_no_callback_is_fine():
    prog.StepProgress(None, "sep_vocals")(0.5)
    prog.report_stage(None, "sep_vocals")


def test_separator_loops_report_and_are_restored(sent):
    calls, emit = sent
    mdx = importlib.import_module("audio_separator.separator.architectures.mdx_separator")
    original = mdx.tqdm

    def loading_mix():  # VR's per-band loop: not model inference, not reported
        return list(mdx.tqdm(range(3)))

    def demix():
        return list(mdx.tqdm(range(4)))

    with prog.separator_progress(prog.StepProgress(emit, "sep_karaoke")):
        assert loading_mix() == [0, 1, 2]
        assert calls == []
        assert demix() == [0, 1, 2, 3]
        with mdx.tqdm(total=2) as bar:
            bar.update(2)  # a second pass can't move the bar back
    assert mdx.tqdm is original
    assert [c[2] for c in calls] == [0.25, 0.5, 0.75, 1.0]

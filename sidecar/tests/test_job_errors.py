"""What the app gets when job.run fails: the reply on the wire, with the pipeline replaced by a stub."""

import threading

import pytest

from vopre_sidecar import api, i18n, models, pipeline, rpc, song_cache, user_errors
from vopre_sidecar.i18n import tr


class DownloadError(Exception):
    pass


@pytest.fixture
def run_job(monkeypatch):
    monkeypatch.setattr(models, "missing", lambda _ids: [])
    before = i18n.language()
    i18n.set_language("en")
    sent = []
    conn = type("Conn", (), {"send": staticmethod(sent.append), "notify": lambda *_args: None})()
    server = rpc.Server(conn)
    api.register(server)

    def run(fails_with=None, **params):
        if fails_with is not None:

            def fail(*_args, **_kwargs):
                raise fails_with

            monkeypatch.setattr(pipeline, "run_full_pipeline", fail)
        params = {"source": {"url": "https://youtu.be/a"}, "dereverb": None, **params}
        server._exclusive.acquire()  # _run releases it
        server._run(server.methods["job.run"], rpc.Request(1, "job.run", params, threading.Event(), conn))
        return sent[-1]["error"]

    yield run
    i18n.set_language(before)


def test_known_failure_is_readable_and_keeps_the_raw_error(run_job, capfd):
    error = run_job(DownloadError("ERROR: [youtube] a: Private video."))
    assert error["code"] == rpc.INTERNAL_ERROR
    assert error["message"] == tr("error.download.private")
    assert error["data"]["type"] == "DownloadError"
    assert error["data"]["messages"] == i18n.in_each_language(lambda: tr("error.download.private"))
    assert "ERROR: [youtube] a: Private video." in error["data"]["traceback"]
    assert capfd.readouterr().err.count("Traceback (most recent call last)") == 1, "logged once"


def test_unknown_failure_is_reported_as_before(run_job, capfd):
    error = run_job(RuntimeError("boom"))
    assert (error["code"], error["message"]) == (rpc.INTERNAL_ERROR, "RuntimeError: boom")
    assert "messages" not in error["data"]
    assert error["data"]["type"] == "RuntimeError" and "boom" in error["data"]["traceback"]
    assert capfd.readouterr().err.count("Traceback (most recent call last)") == 1, "logged once"


def test_other_kinds_of_errors_keep_their_code(run_job, tmp_path):
    assert run_job(pipeline.PipelineCancelled("prepare_audio"))["code"] == rpc.REQUEST_CANCELLED
    assert run_job(rpc.RpcError(rpc.MODELS_MISSING, "x", {"missing": ["a"]}))["data"] == {"missing": ["a"]}
    assert run_job(source={"file": str(tmp_path / "gone.wav")})["code"] == rpc.INVALID_PARAMS


@pytest.mark.parametrize("mode", ["separate", "mmo"])
def test_a_song_without_stems_is_explained_in_plain_words(run_job, mode):
    error = run_job(source={"song": "no such song"}, mode=mode)
    assert error["message"] == tr("error.song_stems_missing")


def test_redoing_a_song_checks_the_drive_it_was_written_to(run_job, monkeypatch, tmp_path):
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(tmp_path / "cache"))
    full = tmp_path / "full"
    full.mkdir()
    song_cache.save_meta(song_cache.SongPaths("Demo"), {"output_dir": str(full)})

    def usage(path):
        return type("Usage", (), {"free": 0 if str(path) == str(full) else 1024**4})

    monkeypatch.setattr(user_errors.shutil, "disk_usage", usage)
    assert "Not enough space" in run_job(source={"song": "Demo"})["message"]
    assert run_job(source={"song": "Other"})["message"] == tr("error.song_stems_missing")

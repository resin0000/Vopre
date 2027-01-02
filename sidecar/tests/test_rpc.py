"""Protocol-level tests. They start the real sidecar process; all but one skip initialize,
so torch is not imported and they run in about a second each."""

import json
import os
import subprocess
import sys
import textwrap
import threading

import pytest

from vopre_sidecar import rpc


@pytest.fixture
def sidecar(tmp_path):
    data = tmp_path / "data"
    env = dict(os.environ)
    env.update(VOPRE_DATA_DIR=str(data), VOPRE_MODELS_DIR=str(data / "models"), VOPRE_SONGS_DIR=str(data / "songs"))
    proc = subprocess.Popen(
        [sys.executable, "-m", "vopre_sidecar"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        env=env,
    )

    def call(message):
        proc.stdin.write((json.dumps(message) + "\n").encode())
        proc.stdin.flush()
        return json.loads(proc.stdout.readline())

    yield proc, call
    proc.kill()
    proc.wait()


def test_ping(sidecar):
    _, call = sidecar
    assert call({"jsonrpc": "2.0", "id": 1, "method": "ping"}) == {"jsonrpc": "2.0", "id": 1, "result": "pong"}


def test_errors(sidecar):
    _, call = sidecar
    assert call({"jsonrpc": "2.0", "id": 2, "method": "nope"})["error"]["code"] == -32601
    assert call({"jsonrpc": "2.0", "id": 3, "method": "songs.list"})["error"]["code"] == -32002
    assert (
        call({"jsonrpc": "2.0", "id": 4, "method": "initialize", "params": {"protocol": 999}})["error"]["code"]
        == -32602
    )
    assert (
        call({"jsonrpc": "2.0", "id": 5, "method": "set_language", "params": {"language": "xx"}})["error"]["code"]
        == -32602
    )


def test_v1_methods_are_gone(sidecar):
    _, call = sidecar
    for i, method in enumerate(["models.status", "models.download"], 10):
        assert call({"jsonrpc": "2.0", "id": i, "method": method})["error"]["code"] == -32601


def test_initialize_catalog_and_models_missing(sidecar, tmp_path):
    """The one test that pays for initialize (imports torch). The models folder is empty and has no
    UVR list, so it also checks that neither models.catalog nor job.run hide a download."""
    _, call = sidecar

    def reply(i, method, params=None):
        msg = {"jsonrpc": "2.0", "id": i, "method": method}
        if params is not None:
            msg["params"] = params
        return call(msg)

    assert reply(20, "models.catalog")["error"]["code"] == -32002
    info = reply(21, "initialize", {"protocol": 5, "language": "en"})["result"]
    assert info["protocol"] == 5
    audio = tmp_path / "a.wav"
    audio.write_bytes(b"")
    for i, (source, sep_mode, size) in enumerate(
        [({"file": str(audio)}, "quality", "medium"), ({"song": "whatever"}, "fast", "small")], 22
    ):
        error = reply(i, "job.run", {"source": source, "sep_mode": sep_mode, "midi": {"game_model_size": size}})[
            "error"
        ]
        assert error["code"] == -32003, error
        missing = error["data"]["missing"]
        assert f"game:{size}" in missing and "beat_this" in missing and "audio-separator:lists" in missing
        has_sep = "Kim_Vocal_2.onnx" in missing or "bs_leap_xe_voc.ckpt" in missing
        assert has_sep == ("file" in source)
        assert "UVR-DeEcho-DeReverb.pth" in missing  # no "dereverb" key: the default model

    # De-reverb: null turns it off (no model needed), anything but a model id is refused
    error = reply(25, "job.run", {"source": {"song": "x"}, "dereverb": None})["error"]
    assert error["code"] == -32003 and "UVR-DeEcho-DeReverb.pth" not in error["data"]["missing"], error
    error = reply(26, "job.run", {"source": {"song": "x"}, "dereverb": "my.ckpt"})["error"]
    assert error["code"] == -32003 and "my.ckpt" in error["data"]["missing"], error
    for i, bad in enumerate([5, "", ["a"]], 27):
        assert reply(i, "job.run", {"source": {"song": "x"}, "dereverb": bad})["error"]["code"] == -32602

    # Custom mode: the shape is checked first; the ids need UVR's list, so they come back as missing
    custom = {"vocals": "a.ckpt", "karaoke": "b.onnx"}
    for i, bad in enumerate([None, {"vocals": "a.ckpt"}, {**custom, "x": "y"}], 30):
        params = {"source": {"file": str(audio)}, "sep_mode": "custom", "custom_sep": bad}
        assert reply(i, "job.run", params)["error"]["code"] == -32602
    error = reply(33, "job.run", {"source": {"file": str(audio)}, "sep_mode": "custom", "custom_sep": custom})["error"]
    assert error["code"] == -32003, error
    assert error["data"]["missing"][:3] == ["audio-separator:lists", "a.ckpt", "b.onnx"]
    assert reply(34, "job.run", {"source": {"file": str(audio)}, "sep_mode": "best"})["error"]["code"] == -32602
    assert os.listdir(info["paths"]["models"]) == []


def test_parse_error(sidecar):
    proc, _ = sidecar
    proc.stdin.write(b"{not json\n")
    proc.stdin.flush()
    assert json.loads(proc.stdout.readline())["error"]["code"] == -32700


def test_shutdown_exits(sidecar):
    proc, call = sidecar
    assert call({"jsonrpc": "2.0", "id": 9, "method": "shutdown"})["result"] is None
    assert proc.wait(timeout=10) == 0


def test_stdin_close_exits(sidecar):
    proc, _ = sidecar
    proc.stdin.close()
    assert proc.wait(timeout=10) == 0


def test_stray_output_never_reaches_protocol_stream():
    """print(), C-level writes to fd 1 and child processes must all land on stderr."""
    script = textwrap.dedent("""
        import os, subprocess, sys
        from vopre_sidecar.__main__ import _claim_stdio
        _, proto = _claim_stdio()
        print("python print")
        os.write(1, b"raw fd write\\n")
        subprocess.run([sys.executable, "-c", "print('child process')"])
        proto.write(b'{"ok":true}\\n')
    """)
    done = subprocess.run([sys.executable, "-c", script], capture_output=True, timeout=30)
    assert done.stdout == b'{"ok":true}\n'
    for noise in (b"python print", b"raw fd write", b"child process"):
        assert noise in done.stderr


def test_child_process_while_main_thread_reads_protocol():
    """Windows: starting a child while the main thread blocks reading the protocol pipe must not hang,
    and the child must not see (or eat) protocol input."""
    script = textwrap.dedent("""
        import subprocess, sys, threading
        from vopre_sidecar.__main__ import _claim_stdio
        proto_in, proto = _claim_stdio()
        def worker():
            child = subprocess.run([sys.executable, "-c", "import sys; print(repr(sys.stdin.read()))"],
                                   capture_output=True, timeout=20)
            proto.write(b"child saw " + child.stdout.strip() + b"\\n")
        threading.Thread(target=worker).start()
        proto.write(b"got " + proto_in.readline())  # blocks until the test writes
    """)
    proc = subprocess.Popen([sys.executable, "-c", script], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    first = proc.stdout.readline()  # the child finishes while the main thread is still blocked
    proc.stdin.write(b"hello\n")
    proc.stdin.flush()
    second = proc.stdout.readline()
    proc.wait(timeout=20)
    assert first == b"child saw ''\n"
    assert second == b"got hello\n"


@pytest.mark.parametrize("fails", [False, True])
def test_the_next_job_can_start_as_soon_as_the_reply_arrives(fails):
    free = []
    conn = type("Conn", (), {"send": lambda _self, _message: free.append(not server._exclusive.locked())})()
    server = rpc.Server(conn)

    @server.method("job", exclusive=True)
    def job(_req):
        if fails:
            raise RuntimeError("boom")

    server._exclusive.acquire()  # _run releases it
    server._run(server.methods["job"], rpc.Request(1, "job", {}, threading.Event(), conn))
    assert free == [True]

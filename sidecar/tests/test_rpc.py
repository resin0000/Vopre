"""Protocol-level tests. They start the real sidecar process but never call initialize,
so torch is not imported and they run in about a second."""

import json
import subprocess
import sys
import textwrap

import pytest


@pytest.fixture
def sidecar():
    proc = subprocess.Popen(
        [sys.executable, "-m", "vopre_sidecar"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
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

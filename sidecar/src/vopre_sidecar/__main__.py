"""
Entry point: `python -m vopre_sidecar`.

stdin/stdout are the protocol channel. torch, audio-separator, tqdm and native libraries
all print to stdout, and one stray line would corrupt the stream. So before anything else
is imported we:
  1. keep private duplicates of fd 0 and fd 1 for protocol messages,
  2. point fd 1 (and the Windows STD_OUTPUT_HANDLE, and sys.stdout) at stderr, and
  3. point fd 0 (and STD_INPUT_HANDLE, and sys.stdin) at NUL.
Everything printed after that goes to stderr, which the frontend writes to its log file.
"""

import os
import sys


def _claim_stdio():
    """Return private (input, output) protocol streams; fd 0 becomes NUL and fd 1 becomes stderr.

    stdin needs the same care as stdout:
    - ffmpeg and other children inherit stdin and may read from it (ffmpeg reads keys like `q`).
    - On Windows, while the main thread blocks in ReadFile on the pipe, any other thread that
      duplicates the same handle blocks too. subprocess.Popen does that for stdin, so a job
      starting ffmpeg would hang until the next message arrived.
    os.dup returns non-inheritable descriptors, so no child process sees the protocol pipes.
    """
    proto_in = os.fdopen(os.dup(0), "rb")
    proto_out = os.fdopen(os.dup(1), "wb", buffering=0)
    null_fd = os.open(os.devnull, os.O_RDONLY)
    os.dup2(null_fd, 0)
    os.close(null_fd)
    os.dup2(2, 1)
    if sys.platform == "win32":
        import ctypes
        import msvcrt

        kernel32 = ctypes.windll.kernel32
        kernel32.SetStdHandle.argtypes = [ctypes.c_uint32, ctypes.c_void_p]
        std_input, std_output = -10 & 0xFFFFFFFF, -11 & 0xFFFFFFFF
        kernel32.SetStdHandle(std_input, msvcrt.get_osfhandle(0))
        kernel32.SetStdHandle(std_output, msvcrt.get_osfhandle(2))
    sys.stdin = open(os.devnull, encoding="utf-8")  # noqa: SIM115 - lives as long as the process
    sys.stdout = sys.stderr
    return proto_in, proto_out


def main():
    proto_in, proto_out = _claim_stdio()
    sys.stderr.reconfigure(encoding="utf-8", errors="backslashreplace", line_buffering=True)

    # CPU thread limits must be set before numpy / torch / onnxruntime load (stdlib only, cheap)
    from . import runtime_env  # noqa: F401

    # isort: split
    from . import api
    from .rpc import Connection, Server

    server = Server(Connection(proto_out))
    api.register(server)
    print(f"[sidecar] ready (pid {os.getpid()})", file=sys.stderr, flush=True)
    try:
        server.serve(proto_in)
    finally:
        # Don't wait for torch / ONNX worker threads: the app has gone or asked us to stop.
        sys.stderr.flush()
        os._exit(0)


if __name__ == "__main__":
    main()

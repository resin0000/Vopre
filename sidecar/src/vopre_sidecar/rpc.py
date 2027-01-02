"""
Minimal JSON-RPC 2.0 over stdio, one JSON object per line (UTF-8).

- Requests run on a small thread pool, so a light call (ping, songs.list) is not stuck
  behind a long job.
- Methods marked `exclusive` (GPU jobs) run one at a time. A second one gets a
  BUSY error right away instead of waiting in a queue the user can't see.
- `$/cancel` {"id": <request id>} sets that request's cancel event. Handlers check it between steps.
- The process exits when stdin closes, so the sidecar never outlives the app.
"""

from __future__ import annotations

import json
import sys
import threading
import traceback
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from typing import Any, BinaryIO

# Standard JSON-RPC codes
PARSE_ERROR = -32700
INVALID_REQUEST = -32600
METHOD_NOT_FOUND = -32601
INVALID_PARAMS = -32602
INTERNAL_ERROR = -32603
# Application codes (the same numbers LSP uses where one exists)
BUSY = -32001
NOT_INITIALIZED = -32002
MODELS_MISSING = -32003
REQUEST_CANCELLED = -32800


class RpcError(Exception):
    def __init__(self, code: int, message: str, data: Any = None):
        super().__init__(message)
        self.code = code
        self.message = message
        self.data = data

    def to_json(self) -> dict:
        err = {"code": self.code, "message": self.message}
        if self.data is not None:
            err["data"] = self.data
        return err


class Connection:
    """Writes messages to the private protocol stream. Thread-safe."""

    def __init__(self, out: BinaryIO):
        self._out = out
        self._lock = threading.Lock()

    def send(self, message: dict) -> None:
        line = json.dumps(message, ensure_ascii=False, separators=(",", ":")) + "\n"
        data = line.encode("utf-8")
        with self._lock:
            self._out.write(data)
            self._out.flush()

    def notify(self, method: str, params: Any = None) -> None:
        msg = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            msg["params"] = params
        self.send(msg)


@dataclass
class Request:
    """What a handler receives."""

    id: Any
    method: str
    params: dict
    cancel: threading.Event
    conn: Connection

    def notify(self, method: str, params: dict) -> None:
        self.conn.notify(method, params)


@dataclass
class Method:
    func: Callable[[Request], Any]
    requires_init: bool = True
    exclusive: bool = False


class Server:
    def __init__(self, conn: Connection, workers: int = 4):
        self.conn = conn
        self.methods: dict[str, Method] = {}
        self.initialized = threading.Event()
        self._pool = ThreadPoolExecutor(max_workers=workers, thread_name_prefix="rpc")
        self._exclusive = threading.Lock()
        self._cancels: dict[Any, threading.Event] = {}
        self._cancels_lock = threading.Lock()
        self._stop = threading.Event()

    def method(self, name: str, *, requires_init: bool = True, exclusive: bool = False):
        def register(func):
            self.methods[name] = Method(func, requires_init, exclusive)
            return func

        return register

    def stop(self) -> None:
        """Ask serve() to return after the current message (used by `shutdown`)."""
        self._stop.set()
        self.cancel_all()

    def cancel_all(self) -> None:
        with self._cancels_lock:
            for event in self._cancels.values():
                event.set()

    # ------------------------------------------------------------------
    def serve(self, inp: BinaryIO) -> None:
        for raw in inp:
            line = raw.strip()
            if line:
                self._handle_line(line)
            if self._stop.is_set():
                break
        # stdin closed or shutdown: let running handlers see the cancel, don't wait for them
        self.cancel_all()

    def _handle_line(self, line: bytes) -> None:
        try:
            msg = json.loads(line)
        except ValueError as exc:
            self._send_error(None, RpcError(PARSE_ERROR, f"parse error: {exc}"))
            return
        if not isinstance(msg, dict) or msg.get("jsonrpc") != "2.0" or not isinstance(msg.get("method"), str):
            self._send_error(
                msg.get("id") if isinstance(msg, dict) else None, RpcError(INVALID_REQUEST, "invalid request")
            )
            return

        method, params, has_id = msg["method"], msg.get("params") or {}, "id" in msg
        if method == "$/cancel":
            with self._cancels_lock:
                event = self._cancels.get(params.get("id"))
            if event is not None:
                event.set()
            return
        if not has_id:
            return  # unknown notification: ignore, as the spec says

        req_id = msg["id"]
        spec = self.methods.get(method)
        if spec is None:
            self._send_error(req_id, RpcError(METHOD_NOT_FOUND, f"method not found: {method}"))
            return
        if not isinstance(params, dict):
            self._send_error(req_id, RpcError(INVALID_PARAMS, "params must be an object"))
            return
        if spec.requires_init and not self.initialized.is_set():
            self._send_error(req_id, RpcError(NOT_INITIALIZED, "call initialize first"))
            return
        if spec.exclusive and not self._exclusive.acquire(blocking=False):
            self._send_error(req_id, RpcError(BUSY, "another job is running"))
            return

        cancel = threading.Event()
        with self._cancels_lock:
            self._cancels[req_id] = cancel
        request = Request(req_id, method, params, cancel, self.conn)
        if method == "shutdown":
            self._run(spec, request)  # inline, so nothing is read after it
        else:
            self._pool.submit(self._run, spec, request)

    def _run(self, spec: Method, request: Request) -> None:
        try:
            result = spec.func(request)
        except Exception as exc:  # noqa: BLE001 - reported below
            result = exc
        finally:
            # Before the reply: the caller may send the next job as soon as it reads it
            with self._cancels_lock:
                self._cancels.pop(request.id, None)
            if spec.exclusive:
                self._exclusive.release()
        try:
            if isinstance(result, Exception):
                raise result
            self.conn.send({"jsonrpc": "2.0", "id": request.id, "result": result})
        except RpcError as err:
            self._send_error(request.id, err)
        except InvalidParams as exc:
            self._send_error(request.id, RpcError(INVALID_PARAMS, str(exc)))
        except Exception as exc:  # noqa: BLE001 - everything else becomes an RPC error
            self._send_internal(request, exc)

    def _send_internal(self, request: Request, exc: Exception) -> None:
        detail = traceback.format_exc()
        print(f"[sidecar] {request.method} failed:\n{detail}", file=sys.stderr, flush=True)
        self._send_error(
            request.id,
            RpcError(
                INTERNAL_ERROR,
                f"{type(exc).__name__}: {exc}",
                {"type": type(exc).__name__, "traceback": detail},
            ),
        )

    def _send_error(self, req_id: Any, err: RpcError) -> None:
        self.conn.send({"jsonrpc": "2.0", "id": req_id, "error": err.to_json()})


class InvalidParams(ValueError):
    """Raise from a handler when the caller sent bad params."""

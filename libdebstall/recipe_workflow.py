# SPDX-License-Identifier: GPL-3.0-or-later
"""Run the host recipe workflow and forward decisions to its caller."""

from collections.abc import Callable
from contextlib import suppress
import json
import os
from pathlib import Path
import selectors
import signal
import socket
import subprocess
from typing import Any


def run_recipe_workflow(
    operation: str, arguments: tuple[str, ...], *, data: Path, metadata: Path,
    progress: Callable[[dict[str, Any]], None], decide: Callable[[dict[str, Any]], str],
    flags: frozenset[str] = frozenset(),
) -> int:
    parent, worker = socket.socketpair()
    with parent, worker, selectors.DefaultSelector() as streams:
        process = subprocess.Popen(
            ["/bin/bash", str(data / "scripts/recipe-session.sh"), str(data), str(metadata), operation, *arguments],
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            env={**os.environ, "DEBSTALL_DECISION_FD": str(worker.fileno()),
                 "DEBSTALL_WORKFLOW_OPTIONS": " ".join(sorted(flags))},
            pass_fds=(worker.fileno(),), start_new_session=True,
        )
        worker.close()
        assert process.stdout is not None and process.stderr is not None
        with process.stdout, process.stderr:
            streams.register(parent, selectors.EVENT_READ, "decision")
            streams.register(process.stdout, selectors.EVENT_READ, "stdout")
            streams.register(process.stderr, selectors.EVENT_READ, "stderr")
            buffers = {"decision": b"", "stdout": b"", "stderr": b""}

            def emit_output(kind: str, data: bytes) -> None:
                progress({"phase": "output", "stream": kind, "detail": data.decode(errors="replace")})

            try:
                while streams.get_map():
                    for key, _ in streams.select():
                        kind = key.data
                        chunk = os.read(key.fd, 65536)
                        if not chunk:
                            streams.unregister(key.fileobj)
                            if kind != "decision" and buffers[kind]:
                                emit_output(kind, buffers[kind])
                            continue
                        lines = (buffers[kind] + chunk).split(b"\n")
                        buffers[kind] = lines.pop()
                        for line in lines:
                            if kind != "decision":
                                emit_output(kind, line + b"\n")
                            else:
                                answer = decide(json.loads(line))
                                parent.sendall((answer + "\n").encode())
                status = process.wait()
                return status if status >= 0 else 128 - status
            finally:
                if process.poll() is None:
                    with suppress(ProcessLookupError):
                        os.killpg(process.pid, signal.SIGTERM)
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        with suppress(ProcessLookupError):
                            os.killpg(process.pid, signal.SIGKILL)
                        process.wait()

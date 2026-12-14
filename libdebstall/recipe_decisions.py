# SPDX-License-Identifier: GPL-3.0-or-later
"""Send host recipe decisions over the engine worker's private socket."""

import gettext
import json
import os
import re
import socket
import sys

_TERMINAL_ESCAPE = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")


def decision(kind: str, prompt: str, default: bool | list[int],
             choices: list[str] | None = None, preview: str | None = None, empty_label: str | None = None) -> str:
    with socket.socket(fileno=os.dup(int(os.environ["DEBSTALL_DECISION_FD"]))) as connection:
        with connection.makefile("rw", encoding="utf-8") as channel:
            channel.write(json.dumps({
                "kind": kind, "prompt": _TERMINAL_ESCAPE.sub("", prompt), "default": default,
                "choices": None if choices is None else [_TERMINAL_ESCAPE.sub("", item) for item in choices],
                "preview": preview, "empty_label": empty_label,
            }) + "\n")
            channel.flush()
            answer = channel.readline()
            if not answer:
                raise EOFError("The recipe frontend disconnected.")
            return answer.rstrip("\n")


if __name__ == "__main__":
    kind, prompt, fallback, *choices = sys.argv[1:]
    if kind == "confirm":
        print(decision(kind, prompt, fallback == "Y"))
    else:
        default = list(range(1, len(choices) + 1)) if fallback == "all" else []
        empty_label = gettext.dgettext("debstall", "Keep only the APT repository") if fallback == "repository" else None
        print(decision(kind, prompt, default, choices, empty_label=empty_label))

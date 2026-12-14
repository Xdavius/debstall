# SPDX-License-Identifier: GPL-3.0-or-later
"""Read and render Debstall engine replies for the terminal."""

import gettext
import json
import locale
import os
import re
import subprocess
import sys
from typing import Any

_ = gettext.translation("debstall", fallback=True).gettext


def ask(event: dict[str, Any]) -> bool | list[int]:
    default = event["default"]
    if event["preview"]:
        print(event["preview"], end="")
    if event["kind"] == "confirm":
        while True:
            try:
                reply = input(f'{event["prompt"]} [{"Y/n" if default else "y/N"}] ').strip().lower()
            except EOFError:
                return False
            if not reply:
                return bool(default)
            if reply in ("y", "yes", "o", "oui", "n", "no", "non"):
                return reply in ("y", "yes", "o", "oui")
    choices = event["choices"]
    print(event["prompt"])
    color = sys.stdout.isatty() and not os.getenv("NO_COLOR") and os.getenv("TERM") != "dumb"
    red, cyan, reset = ("\033[1;31m", "\033[1;36m", "\033[0m") if color else ("", "", "")
    empty_label = event.get("empty_label") or _("Select none")
    print(f"  {red}0{reset}  {empty_label}")
    for index, choice in enumerate(choices, start=1):
        print(f"  {cyan}{index}{reset}  {choice}")
    prompt = (_("Choose package numbers separated by spaces [0]: ") if not default
              else _("Choose package numbers separated by spaces") + " ")
    while True:
        try:
            reply = input(prompt).strip().lower()
        except EOFError:
            return []
        if not reply:
            return default
        if reply in ("y", "yes", "o", "oui"):
            return list(range(1, len(choices) + 1))
        if reply in ("0", "n", "no", "non"):
            return []
        selected = []
        for token in reply.split():
            match = re.fullmatch(r"([0-9]{1,6})(?:(?:-|\.\.)([0-9]{1,6}))?", token)
            if not match:
                break
            first = int(match[1])
            last = int(match[2] or match[1])
            if not 1 <= first <= last <= len(choices):
                break
            selected.extend(range(first, last + 1))
        else:
            return selected
        print(_("Invalid package selection."), file=sys.stderr)


def render(method: str, result: Any, arguments: list[str]) -> int:
    if method == "groups.names":
        locale.setlocale(locale.LC_COLLATE, "")
        for name in sorted(result, key=locale.strxfrm):
            print(name)
        return 0 if result else 1
    if method == "groups.list":
        if not result:
            print(_("Nothing installed yet"), file=sys.stderr)
            return 1
        for group in result:
            print(group["name"])
            for package in group["packages"]:
                print(f'  {package["spec"]}  {package["version"]}')
        return 0
    if method == "packages.files":
        for path in result:
            print(re.sub(r"│([^ /])", r"│──\1", re.sub(r"[^-][^/]*/", "  │", path)))
        return 0
    if method == "packages.info":
        if len(arguments) == 2:
            value = result.get(arguments[1])
            if not value:
                print(_("Key '%s' does not exist") % arguments[1], file=sys.stderr)
                return 1
            print(value)
            return 0
        labels = {
            "name": "name", "base": "base", "version": "version", "pacversion": "Debstall version",
            "size": "size", "description": "description", "date_installed": "date installed",
            "apt_repository": "APT repository at registration", "homepage": "homepage",
            "license": "license", "remote_repo": "remote repo", "mask": "mask", "maintainer": "maintainer",
            "recipe_dependencies": "Debstall dependencies", "dependencies": "dependencies",
            "install_type": "install type", "upg": "upgrade", "mbp": "modified by Debstall",
        }
        for key, label in labels.items():
            if key == "pacversion" and result[key] == result["version"] or key == "mbp" and not arguments[0].endswith("-deb"):
                continue
            if result[key]:
                print(f"{_(label)}: {result[key]}")
        return 0
    return int(result["status"])


def engine_command(engine: str) -> list[str]:
    if os.geteuid() == 0 or os.getenv("DEBSTALL_TERMINAL_ROOT") != "1":
        return [engine]
    user = os.getenv("SUDO_USER") or os.environ["DEBSTALL_USER"]
    forwarded = ("DEBSTALL_BUILD_CORES", "DEBSTALL_DOWNLOADER", "DEBSTALL_PAYLOAD", "DEBSTALL_TMPDIR",
                 "DEBSTALL_SUPPRESS_SOLUTIONS", "NO_COLOR")
    settings = [f"{name}={os.environ[name]}" for name in forwarded if name in os.environ]
    return ["/usr/bin/sudo", f"SUDO_USER={user}", *settings, engine]


def run(engine: str, method: str, arguments: list[str]) -> int:
    options = os.environ.get("DEBSTALL_TERMINAL_OPTIONS", "").split()
    if method.startswith("groups."):
        params: dict[str, Any] = {}
    elif method in ("packages.info", "packages.files"):
        params = {"name": arguments[0]}
    elif method == "recipes.upgrade":
        params = {"options": options}
    else:
        params = {"arguments": arguments, "options": options}
    with subprocess.Popen(engine_command(engine), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True, encoding="utf-8") as process:
        assert process.stdin is not None and process.stdout is not None

        def send(identifier: int, operation: str, values: dict[str, Any]) -> None:
            print(json.dumps({"version": 1, "id": identifier, "method": operation, "params": values}),
                  file=process.stdin, flush=True)

        send(0, method, params)
        reply_id = 0
        try:
            for line in process.stdout:
                response = json.loads(line)
                if "error" in response:
                    print(response["error"]["message"], file=sys.stderr)
                    return 1
                if "event" in response:
                    event = response["event"]
                    if event["phase"] == "decision":
                        reply_id += 1
                        send(reply_id, "recipes.answer", {"decision": event["decision"], "answer": ask(event)})
                    elif event["phase"] == "output":
                        target = sys.stderr if event.get("stream") == "stderr" else sys.stdout
                        print(event["detail"], file=target, end="", flush=True)
                elif response["id"] == 0:
                    return render(method, response["result"], arguments)
        finally:
            process.stdin.close()
    print(_("Debstall engine stopped before replying."), file=sys.stderr)
    return 1


if __name__ == "__main__":
    try:
        sys.exit(run(sys.argv[1], sys.argv[2], sys.argv[3:]))
    except KeyboardInterrupt:
        sys.exit(130)
    except OSError as error:
        print(error, file=sys.stderr)
        sys.exit(1)

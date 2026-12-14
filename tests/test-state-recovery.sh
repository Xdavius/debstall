#!/bin/bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT

PYTHONPATH="$root" python3 -B - "$work" <<'PY'
from pathlib import Path
import sys
from unittest.mock import patch
from libdebstall import InstalledGroup, InstalledPackage
from libdebstall import state

directory = Path(sys.argv[1]) / "metadata"
records = {"sample": '_name="sample"\n', "sample-dev": '_name="sample-dev"\n'}
targets = ("sample:amd64=1.0", "sample-dev:amd64=1.0")
write = state._write

def interrupt_second(path, text, mode=0o644):
    if path.name == "sample-dev":
        raise OSError("test interruption")
    write(path, text, mode)

with patch.object(state, "unverified_installations", return_value=()):
    with patch.object(state, "_write", side_effect=interrupt_second):
        try:
            state.write_records(directory, records, targets)
        except OSError:
            pass
        else:
            raise AssertionError("interruption was not propagated")
    assert (directory / "sample").is_file() and not (directory / "sample-dev").exists()
    assert (directory / state._PENDING).stat().st_mode & 0o777 == 0o600
    state.write_records(directory, {"separate": '_name="separate"\n'})
    assert (directory / "sample-dev").read_text() == records["sample-dev"]
    assert not (directory / state._PENDING).exists()

(directory / "sample-dev").unlink()
with patch.object(state, "unverified_installations", return_value=()):
    with patch.object(state, "_write", side_effect=interrupt_second):
        try:
            state.write_records(directory, records, targets)
        except OSError:
            pass
        else:
            raise AssertionError("interruption was not propagated")

def verify(versions):
    return () if not versions else ("sample-dev:amd64=1.0",)

with patch.object(state, "unverified_installations", side_effect=verify):
    state.write_records(directory, {"replacement": '_name="replacement"\n'})
assert not (directory / state._PENDING).exists()
assert not (directory / "sample").exists() and not (directory / "sample-dev").exists()
assert (directory / "separate").is_file() and (directory / "replacement").is_file()

preferences = directory.parent / "preferences"
preferences.mkdir()
pin = preferences / "replacement-pin"
pin.touch()
packages = (
    InstalledPackage("replacement", "sample", "amd64", "2.0"),
    InstalledPackage("separate", "sample-dev", "all", "2.0"),
)
with patch("libdebstall.list_installed", return_value=(InstalledGroup("sample-repo", packages),)):
    with patch.object(state, "unverified_installations", return_value=("sample:amd64=3.0",)):
        try:
            state.remove_records(directory, ("replacement", "separate"), preferences, ("sample:amd64=3.0",))
        except ValueError:
            pass
        else:
            raise AssertionError("an unverified restoration removed metadata")
        assert (directory / "replacement").exists() and pin.exists()
    with patch.object(state, "unverified_installations", return_value=()) as confirm:
        state.remove_records(directory, ("replacement", "separate"), preferences, ("sample:amd64=2.0", "sample-dev=2.0"))
        confirm.assert_called_once_with(("sample:amd64=2.0", "sample-dev:all=2.0"))
assert not (directory / "replacement").exists() and not pin.exists()
assert not (directory / "separate").exists()
state.write_records(directory, {"held": '_name="held"\n'})
state.set_recipe_hold(directory, "held", True)
state.set_recipe_hold(directory, "held", True)
assert (directory / "held").read_text().count("_upgrade=false") == 1
state.set_recipe_hold(directory, "held", False)
assert (directory / "held").read_text() == '_name="held"\n'
PY

source "$root/misc/scripts/runtime.sh"
source "$root/misc/scripts/host-build.sh"
declare -A DEBSTALL_HOST_ANSWERS=([edit:sample]=no [replace:old]=yes)
declare -A DEBSTALL_HOST_SELECTIONS=([pkgbase:sample]='2' [optdeps:sample]='0')
stacktrace() { :; }
host_recipe_confirm_ui() { return 99; }
host_recipe_pick_ui() { return 99; }
DISABLE_PROMPTS=yes

host_recipe_confirm edit:sample Y Edit
[[ $answer == 0 ]]
host_recipe_confirm replace:old N Replace
[[ $answer == 1 ]]
host_recipe_confirm essential:sample Y Essential
[[ $answer == 1 ]]

outputs=(sample sample-dev)
selected_outputs=()
host_recipe_pick pkgbase sample outputs selected_outputs
[[ ${selected_outputs[*]} == sample-dev ]]
host_recipe_pick optdeps sample outputs selected_outputs
[[ ${#selected_outputs[@]} == 0 ]]
host_recipe_pick pkgbase other outputs selected_outputs
[[ ${selected_outputs[*]} == 'sample sample-dev' ]]

printf '%s\n' 'PASS: recover interrupted records and run legacy decisions without a terminal'

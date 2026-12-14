#!/bin/bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
export DEBSTALL_EXEC_TEST="$work" LC_ALL=C
mkdir "$work/bin"
cat > "$work/bin/apt-get" <<'SH'
#!/bin/bash
printf '%s\n' "$*" >> "$DEBSTALL_EXEC_TEST/actions"
if [[ $1 == -s ]]; then
    cat "$DEBSTALL_EXEC_TEST/preview"
else
    [[ $1 == -y && $DEBIAN_FRONTEND == noninteractive ]] || exit 99
    printf '%s\n' 'APT execution output'
    [[ ! -e $DEBSTALL_EXEC_TEST/fail ]] || exit 42
fi
SH
cat > "$work/bin/sudo" <<'SH'
#!/bin/bash
[[ $1 == -n && $2 == apt-get ]] || exit 2
shift
exec "$@"
SH
cat > "$work/bin/dpkg-query" <<'SH'
#!/bin/bash
printf 'demo\tamd64\t1.0\tinstalled\ndemo\ti386\t0.9\tinstalled\ndata\tall\t2.0\tinstalled\n'
SH
chmod +x "$work/bin/"*
export PATH="$work/bin:$PATH"

PYTHONPATH="$root" python3 -B - "$work" <<'PY'
from pathlib import Path
import os
import subprocess
import sys
from unittest.mock import patch
from libdebstall import InstalledGroup, InstalledPackage
from libdebstall.apt_packages import plan_apt
from libdebstall.execution import execute_transaction, plan_local_install, unverified_installations
from libdebstall.planning import TransactionPlan, simulate_transaction

work = Path(sys.argv[1])
preview = work / "preview"
actions = work / "actions"

def fixture_preview(arguments):
    return subprocess.check_output(["apt-get", "-s", *arguments], text=True)

def fixture_commit(plan, interactive, output):
    result = subprocess.run(["apt-get", "-y", *plan.arguments],
                            env={**os.environ, "DEBIAN_FRONTEND": "noninteractive"},
                            capture_output=True, text=True)
    output(result.stdout)
    return result.returncode

patch("libdebstall.planning.preview_apt", fixture_preview).start()
patch("libdebstall.execution._apply_bindings", fixture_commit).start()
preview.write_text("Inst demo (1.0 Debian:stable [amd64])\nConf demo (1.0 Debian:stable [amd64])\n")
plan = simulate_transaction(("--no-remove", "install", "demo:amd64=1.0"), allowed_removals=())
assert not plan.status

assert execute_transaction(plan, confirmed=False).disposition == "declined"
assert len(actions.read_text().splitlines()) == 1

preview.write_text("Inst demo (1.0 Debian:stable [amd64])\nRemv unrelated [3.0]\n")
blocked = execute_transaction(plan, confirmed=True)
assert blocked.disposition == "blocked" and blocked.current_plan.unexpected_removal == "unrelated"

preview.write_text("Inst demo (1.1 Debian:stable [amd64])\n")
changed = execute_transaction(plan, confirmed=True)
assert changed.disposition == "changed"
assert all(line.startswith("-s ") for line in actions.read_text().splitlines())

preview.write_text(plan.preview)
events = []
result = execute_transaction(plan, confirmed=True, progress=events.append)
assert result.disposition == "applied" and result.status == 0
assert [event.phase for event in events] == ["revalidate", "apply", "output", "complete"]
assert events[2].detail == "APT execution output\n"
assert actions.read_text().splitlines()[-1] == "-y --no-remove install demo:amd64=1.0"

(work / "fail").touch()
events = []
failed = execute_transaction(plan, confirmed=True, progress=events.append)
assert failed.disposition == "failed" and failed.status == 42
assert events[-1].detail == "apt_failed"

(work / "fail").unlink()
package = work / "demo.deb"
package.write_bytes(b"fixture")
local = plan_local_install((package,))
package.write_bytes(b"modified")
actions_before = actions.read_text()
events = []
changed = execute_transaction(local, confirmed=True, progress=events.append)
assert changed.disposition == "changed" and events[-1].detail == "artifact_changed"
assert actions.read_text() == actions_before

local = plan_local_install((package,))
assert execute_transaction(local, confirmed=True).disposition == "applied"
assert actions.read_text().splitlines()[-1].endswith(f"install {package}")

missing = unverified_installations(("demo:amd64=1.0", "demo:i386=1.0", "data:all=2.0"))
assert missing == ("demo:i386=1.0",)

recipe = InstalledGroup("custom", (InstalledPackage("custom", "demo", "amd64", "1.0"),))
preview.write_text("Inst demo [1.0] (2.0 Debian:stable [amd64])\nInst data [1.0] (2.0 Debian:stable [all])\n")
base = simulate_transaction(("--no-remove", "upgrade"), allowed_removals=())
native = TransactionPlan(("--no-remove", "install", "data=2.0"), "Inst data [1.0] (2.0 Debian:stable [all])\n")
with patch("libdebstall.apt_packages.list_installed", return_value=(recipe,)):
    with patch("libdebstall.apt_packages.simulate_transaction", side_effect=[base, native]) as mock:
        assert plan_apt("upgrade", metadata=work) == native
        mock.assert_called_with(native.arguments, allowed_removals=())
    with patch("libdebstall.apt_packages.simulate_transaction", side_effect=[base, base]):
        try:
            plan_apt("upgrade", metadata=work)
        except ValueError as error:
            assert "Debstall recipe package: demo" in str(error)
        else:
            raise AssertionError("APT is about to replace a recipe package")
PY

printf '%s\n' 'PASS: shared transaction execution, plan drift, output and APT failures'

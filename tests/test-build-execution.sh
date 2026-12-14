#!/bin/bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
export LC_ALL=C

printf 'pkgname=sample\narch=(amd64 i386)\n' > "$work/sample.pacscript"
cat > "$work/worker" <<'SH'
#!/bin/bash
set -eu
[[ $1 == --arch && $3 == --output && $5 == --suite ]]
printf 'building %s for %s\n' "$2" "$6"
touch "$4/sample_1.0_$2.deb" "$4/sample-doc_1.0_all.deb"
if [[ $2 == i386 && -e "${7%/*}/mutate" ]]; then
    printf '# recipe changed during build\n' >> "$7"
fi
SH
PYTHONPATH="$root" python3 -B - "$work" <<'PY'
from pathlib import Path
import sys
from libdebstall.builds import build_recipe
from libdebstall.planning import plan_install

work = Path(sys.argv[1])
recipe = work / "sample.pacscript"
plan = plan_install(recipe, "sample", native="amd64", suite="debian:trixie",
                    build_only=True, requested=("i386",))
events = []
result = build_recipe(plan, runner=work / "worker",
                      workspace=work / "output", progress=events.append)
assert result.status == 0
assert {path.name for path in result.artifacts} == {
    "sample_1.0_amd64.deb", "sample_1.0_i386.deb", "sample-doc_1.0_all.deb",
}
assert [event.phase for event in events] == ["start", "output", "complete"] * 2
assert events[1].detail == "building amd64 for trixie\n"
assert events[-1].architecture == "i386"

(work / "mutate").touch()
events = []
failed = build_recipe(plan, runner=work / "worker",
                      workspace=work / "second-output", progress=events.append)
assert failed.status == 1 and not failed.artifacts
assert events[-1].detail == "recipe changed during the build"
PY

# A failure in the legacy host build and its Ctrl-C handler must leave the
# already installed package alone. All commands are mocked.
for failure in install interrupt; do
    if bash -s -- "$root" "$failure" "$work" <<'SH'
set -eu
root="$1" failure="$2" work="$3"
stacktrace() { :; }
fancy_message() { :; }
error_log() { :; }
cleanup() { printf '%s\n' 'cleanup' >> "$work/actions"; }
is_apt_package_installed() { return 0; }
dpkg-deb() { printf '%s' 'sample:amd64=1.0'; }
apt_host_artifact() {
    printf 'install %s\n' "$*" >> "$work/actions"
    return 1
}
sudo() {
    printf '%s\n' "$*" >> "$work/actions"
    return 1
}
source <(sed -n '/^function install_deb() {$/,/^}$/p' "$root/misc/scripts/build.sh")
source <(sed -n '/^function trap_ctrlc() {$/,/^}$/p' "$root/misc/scripts/package-base.sh")
DEBSTALL_INSTALL=1 priority=optional pacname=sample gives= STAGEDIR="$work"
if [[ $failure == install ]]; then
    install_deb sample 1.0 amd64
else
    trap_ctrlc
fi
SH
    then
        exit 1
    fi
done
grep -Fxq 'cleanup' "$work/actions"
grep -Fq 'install rebuild ' "$work/actions"
if grep -Eq 'apt-get purge|dpkg -r' "$work/actions"; then exit 1; fi

printf '%s\n' 'PASS: reusable build worker, multiarch artifacts, stale recipes and safe failure cleanup'

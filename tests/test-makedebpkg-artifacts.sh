#!/bin/bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
source "$root/apps/makedebpkg/lib/artifacts.sh"
fail() { printf '%s\n' "$*" >&2; exit 1; }
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/out with spaces" "$work/rollback"
printf 'first\n' > "$work/one.deb"
printf 'second\n' > "$work/two.deb"
out="$work/out with spaces"

publish_artifacts "$out" print0 "$work/one.deb" "$work/two.deb" > "$work/manifest"
printf '%s\0' "$out/one.deb" "$out/two.deb" | cmp - "$work/manifest"
cmp "$work/one.deb" "$out/one.deb"
cmp "$work/two.deb" "$out/two.deb"

mkdir "$work/existing"
printf 'already there\n' > "$work/existing/two.deb"
if publish_artifacts "$work/existing" print0 "$work/one.deb" "$work/two.deb" > "$work/manifest" 2>/dev/null; then
    exit 1
fi
[[ ! -s $work/manifest && ! -e $work/existing/one.deb ]]
grep -Fxq 'already there' "$work/existing/two.deb"

# Simulate a competing writer after the preflight collision check.
mv() {
    local destination="${@: -1}"
    if [[ $destination == */two.deb ]]; then
        printf 'competing file\n' > "$destination"
    fi
    command mv "$@"
}
if publish_artifacts "$work/rollback" print0 "$work/one.deb" "$work/two.deb" > "$work/manifest" 2>/dev/null; then
    exit 1
fi
[[ ! -s $work/manifest && ! -e $work/rollback/one.deb ]]
grep -Fxq 'competing file' "$work/rollback/two.deb"

cmp <("$root/makedebpkg" --help) <("$root/debstall-sh" --clean-build --help)
printf '%s\n' 'PASS: NUL-separated paths, collision handling, rollback and compatibility entry point'

#!/bin/bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
export SCRIPTDIR="$work/share" LC_ALL=C
mkdir -p "$SCRIPTDIR/repo" "$work/first" "$work/second"
ln -s -- "$root/misc/scripts" "$SCRIPTDIR/scripts"
ln -s -- "$root/libdebstall" "$SCRIPTDIR/libdebstall"
printf '%s\n' driver10 driver2 driver-masked split:pkgbase split:driver > "$work/first/packagelist"
printf '%s\n' driver1 > "$work/second/packagelist"
printf 'file://%s @first\nfile://%s @second\nfile://%s\n' \
    "$work/first" "$work/second" "$work/missing" > "$SCRIPTDIR/repo/debstallrepo"
cat > "$work/first/srclist" <<'LIST'
---
pkgbase = driver10
    pkgdesc = Hardware Tool

pkgname = driver10
---
pkgbase = split
    pkgdesc = Split tool group

pkgname = pkgbase

pkgname = driver
    pkgdesc = Extended Hardware = Tool
    depends = libfirst
    depends = libsecond
---
pkgbase = unrelated
    pkgdesc = Unrelated recipe

pkgname = driver
    pkgdesc = Wrong parent
---
LIST

run_search() {
    SEARCH="$1" DESCON="${2:-}" bash -c '
        stacktrace() { :; }
        error_log() { :; }
        check_url() { :; }
        fancy_message() { shift; printf "$1\n" "${@:2}" >&2; }
        array.contains() {
            local -n entries="$1"
            local entry
            for entry in "${entries[@]}"; do
                [[ $entry != "$2" ]] || return 0
            done
            return 1
        }
        getMasks() { local -n result="$1"; result=(driver-masked); }
        source "$SCRIPTDIR/scripts/search.sh"
    '
}

run_search '^driver[[:digit:]]+$' | awk '{print $1}' > "$work/all"
printf '%s\n' driver1 driver2 driver10 | diff -u - "$work/all"
run_search '^driver[[:digit:]]+$@first' | awk '{print $1}' > "$work/scoped"
printf '%s\n' driver10 driver2 | diff -u - "$work/scoped"
run_search '^split:' | awk '{print $1}' > "$work/split"
printf '%s\n' split:driver split:pkgbase | diff -u - "$work/split"

if run_search driver-masked > "$work/out" 2> "$work/error"; then exit 1; fi
[[ ! -s $work/out ]]
grep -Fq 'There is no package with the name' "$work/error"
if run_search '^Driver' > "$work/out" 2> "$work/error"; then exit 1; fi
[[ ! -s $work/out ]]
if run_search 'driver@unknown' > "$work/out" 2> "$work/error"; then exit 1; fi
[[ ! -s $work/out ]]
run_search 'hardware' true > "$work/description"
grep -Fq 'driver10 - Hardware Tool' "$work/description"
grep -Fq 'split:driver - Extended Hardware = Tool' "$work/description"
run_search "'Hardware Tool'@first" true > "$work/description"
grep -Fq 'driver10 - Hardware Tool' "$work/description"
if grep -Fq 'split:driver' "$work/description"; then exit 1; fi
run_search 'split:driver@first' true > "$work/description"
grep -Fq 'split:driver - Extended Hardware = Tool' "$work/description"

INFOQUERY=split:driver PACKAGE=split CHILD=driver SEARCHINFO=true \
    run_search '' > "$work/details"
grep -Fq 'depends = libsecond' "$work/details"
if grep -Fq 'Wrong parent' "$work/details"; then exit 1; fi
INFOQUERY=split:driver@first PACKAGE=split:pkgbase@first CHILD=driver SEARCHINFO=true \
    run_search '' > "$work/details"
grep -Fq 'pkgdesc = Extended Hardware = Tool' "$work/details"

PYTHONPATH="$root" python3 -B - "$work" <<'PY'
from pathlib import Path
import sys
from libdebstall import CatalogFailure, RecipeDetails, get_recipe_details, search

work = Path(sys.argv[1])
first, second, missing = (f"file://{work / name}" for name in ("first", "second", "missing"))
result = search((first, second, missing), r"^driver", masked={"driver-masked"})
assert [(hit.identifier, hit.catalog) for hit in result.matches] == [
    ("driver10", first), ("driver2", first), ("driver1", second),
]
assert len(result.failures) == 1
assert result.failures[0].catalog == missing
assert result.failures[0].detail
empty = search((first,), "^missing$")
assert not empty.matches and not empty.failures
descriptions = search((first, missing), "hardware", by_description=True)
assert [(hit.identifier, hit.description) for hit in descriptions.matches] == [
    ("driver10", "Hardware Tool"),
    ("split:driver", "Extended Hardware = Tool"),
]
assert len(descriptions.failures) == 1
details = get_recipe_details(first, "split:driver")
assert isinstance(details, RecipeDetails)
assert details.identifier == "split:driver"
assert details.fields[-2:] == (("depends", "libfirst"), ("depends", "libsecond"))
assert get_recipe_details(first, "absent:driver") is None
assert isinstance(get_recipe_details(missing, "split:driver"), CatalogFailure)
PY

printf '%s\n' 'PASS: shared catalog search, aliases, descriptions, split details and read-only failure reporting'

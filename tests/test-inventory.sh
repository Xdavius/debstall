#!/bin/bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
source "$root/misc/scripts/package-groups.sh"

work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
export METADIR="$work/metadata" SCRIPTDIR="$root" LC_ALL=C
export INVENTORY_TEST_DPKG="$work/dpkg"
mkdir "$METADIR" "$work/bin"
cat > "$work/bin/dpkg-query" <<'SH'
#!/bin/bash
[[ $1 == -W && $2 == -f=* ]] || exit 1
if [[ $2 == *'Modified-By-Debstall'* && ${@: -1} == classic ]]; then
    printf 'installed\tclassic\t1.0-debstall1\t\tfixture\t\t\t\tTracked package'
    exit 0
fi
cat "$INVENTORY_TEST_DPKG"
SH
chmod +x "$work/bin/dpkg-query"
export PATH="$work/bin:$PATH"

write_record() {
    local id="$1" group="$2" binary="$3" version="$4"
    printf '_name="%s"\n_pkgbase="%s"\n_gives="%s"\n_version="%s"\n' \
        "$id" "$group" "$binary" "$version" > "$METADIR/$id"
}

write_record classic '' '' 1.0-debstall1
write_record stale '' '' 1.0-debstall1
write_record libsplit split libsplit 2.0-debstall1
write_record split-data split split-data 2.0-debstall1
write_record source source '' 3.0-1
printf '_debian_source_group="true"\n' >> "$METADIR/source"
write_record vendor-repo '' '' 1.0-debstall1
write_record vendor-tool vendor-repo vendor-tool 1.0
printf '_apt_repo_arch="amd64"\n' >> "$METADIR/vendor-tool"
write_record vendor-stale vendor-repo vendor-stale 1.0
printf '_apt_repo_arch="amd64"\n' >> "$METADIR/vendor-stale"
ln -s -- "$METADIR/classic" "$METADIR/alias"
printf 'touch %q\n' "$work/executed" >> "$METADIR/classic"
printf '%s\n' 'declare -a _mask=([0]="blocked" [1]="split:blocked")' >> "$METADIR/classic"
printf '%s\n' '_mask=("older-syntax")' >> "$METADIR/split-data"
printf '_upgrade=false\n' >> "$METADIR/classic"
printf '%s\n' \
    $'classic\tamd64\t1.0-debstall1\tconfig-files' \
    $'classic\tamd64\t1.0-debstall1\tinstalled' \
    $'stale\tamd64\t1.1-1\tinstalled' \
    $'libsplit\ti386\t2.0-debstall1\tinstalled' \
    $'libsplit\tamd64\t2.0-debstall1\tinstalled' \
    $'split-data\tall\t2.0-debstall1\tinstalled' \
    $'source\tamd64\t3.0-1\tinstalled' \
    $'vendor-repo\tall\t1.0-debstall1\tinstalled' \
    $'vendor-tool\tamd64\t1.1\tinstalled' \
    $'vendor-stale\ti386\t1.1\tinstalled' > "$INVENTORY_TEST_DPKG"

[[ $(python3 -IB "$root/libdebstall/inventory_adapter.py" mask-owner "$METADIR" blocked) == classic ]]
masks="$(python3 -IB "$root/libdebstall/inventory_adapter.py" masks "$METADIR")"
[[ $masks == $'blocked\nsplit:blocked\nolder-syntax' ]]
[[ ! -e $work/executed ]]
PYTHONPATH="$root" python3 -B - "$METADIR" <<'PY'
from pathlib import Path
import sys
from libdebstall.inspection import installed_info

info = installed_info(Path(sys.argv[1]), "classic")
assert info["upg"] == "hold"
assert info["mask"] == "blocked split:blocked"
assert info["description"] == "Tracked package"
PY
[[ ! -e $work/executed ]]


package_group_flat > "$work/flat"
diff -u - "$work/flat" <<'EXPECTED'
classic
libsplit
source
split-data
stale
vendor-repo
vendor-tool
EXPECTED

package_group_list > "$work/groups"
diff -u - "$work/groups" <<'EXPECTED'
classic
  classic:amd64  1.0-debstall1
source
  source:amd64  3.0-1
split
  libsplit:amd64  2.0-debstall1
  libsplit:i386  2.0-debstall1
  split-data  2.0-debstall1
vendor-repo
  vendor-repo  1.0-debstall1
  vendor-tool:amd64  1.1
EXPECTED

PYTHONPATH="$root" python3 -B - "$work/groups" <<'PY'
import os
from pathlib import Path
import sys
from libdebstall import list_installed

groups = list_installed(Path(os.environ["METADIR"]))
assert groups[-1].packages[-1].metadata_name == "vendor-tool"
assert groups[-1].packages[-1].architecture == "amd64"
lines = []
for group in groups:
    lines.append(group.name)
    lines.extend(f"  {member.spec}  {member.version}" for member in group.packages)
assert "\n".join(lines) + "\n" == Path(sys.argv[1]).read_text()
PY

[[ ! -e $work/executed ]]

# APT can leave configuration files and Debstall's record behind after removal.
sed -i '/^classic.*installed$/d; /^vendor-tool.*installed$/d' "$INVENTORY_TEST_DPKG"
package_group_flat > "$work/flat"
if grep -Fxq -e classic -e vendor-tool "$work/flat"; then exit 1; fi
package_group_list > "$work/groups"
if grep -Eq '^classic$|^  vendor-tool:' "$work/groups"; then exit 1; fi
[[ -f $METADIR/classic && -f $METADIR/vendor-tool ]]
if python3 -IB "$root/libdebstall/inventory_adapter.py" has-name "$METADIR" classic; then exit 1; fi
[[ $(python3 -IB "$root/libdebstall/inventory_adapter.py" masks "$METADIR") == older-syntax ]]

cat > "$work/bin/dpkg-query" <<'SH'
#!/bin/bash
printf '%s\n' 'dpkg state unavailable' >&2
exit 2
SH
if package_group_list > "$work/out" 2> "$work/error"; then exit 1; fi
[[ ! -s $work/out ]]
grep -Fxq 'dpkg state unavailable' "$work/error"
if package_group_flat > "$work/out" 2> "$work/error"; then exit 1; fi
[[ ! -s $work/out ]]
grep -Fxq 'dpkg state unavailable' "$work/error"

mkdir "$work/empty"
if METADIR="$work/empty" package_group_flat > "$work/out" 2> "$work/error"; then exit 1; fi
[[ ! -s $work/out && ! -s $work/error ]]
printf '%s\n' 'PASS: shared inventory, removed packages, legacy versions and dpkg failures'

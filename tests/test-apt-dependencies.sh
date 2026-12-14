#!/bin/bash
set -euo pipefail

if ! /usr/bin/python3 -B -c 'import apt' 2>/dev/null; then
    printf '%s\n' 'SKIP: dependency integration test requires python3-apt'
    exit 0
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/archive" "$work/lists/partial" "$work/cache" "$work/no-config"
cat > "$work/sources.list" <<EOF
deb [trusted=yes] file:$work/archive ./
EOF
cat > "$work/apt.conf" <<EOF
APT::Architecture "amd64";
APT::Architectures { "amd64"; "i386"; };
APT::Sandbox::User "$(id -un)";
APT::Get::List-Cleanup "false";
Dir::Etc::main "/dev/null";
Dir::Etc::parts "$work/no-config";
Dir::Etc::sourcelist "$work/sources.list";
Dir::Etc::sourceparts "$work/no-config";
Dir::State::status "$work/status";
Dir::State::lists "$work/lists";
Dir::State::extended_states "$work/extended_states";
Dir::Cache "$work/cache";
Dir::Cache::pkgcache "";
Dir::Cache::srcpkgcache "";
EOF

cat > "$work/status" <<'STATUS'
Package: debstall-test-installed
Status: install ok installed
Maintainer: Test <test@example.invalid>
Architecture: amd64
Version: 4.0
Installed-Size: 64
Provides: debstall-test-virtual (= 2.0), debstall-test-unversioned
Description: Installed dependency fixture

Package: debstall-test-foreign
Status: install ok installed
Maintainer: Test <test@example.invalid>
Architecture: i386
Multi-Arch: foreign
Version: 1.0
Installed-Size: 10
Description: Foreign dependency fixture
STATUS

cat > "$work/archive/Packages" <<'PACKAGES'
Package: debstall-test-same
Maintainer: Test <test@example.invalid>
Architecture: i386
Multi-Arch: same
Version: 3.0
Filename: ./same.deb
Size: 64
Installed-Size: 32
Description: Explicit foreign dependency fixture

Package: debstall-test-available
Maintainer: Test <test@example.invalid>
Architecture: amd64
Version: 2.0
Filename: ./available.deb
Size: 64
Installed-Size: 32
Description: Native dependency fixture

Package: debstall-test-all
Maintainer: Test <test@example.invalid>
Architecture: all
Version: 1.0
Filename: ./all.deb
Size: 64
Installed-Size: 32
Description: Architecture-independent dependency fixture

Package: debstall-test-allowed
Maintainer: Test <test@example.invalid>
Architecture: i386
Multi-Arch: allowed
Version: 1.0
Filename: ./allowed.deb
Size: 64
Installed-Size: 32
Description: Explicit any-architecture dependency fixture
PACKAGES

export APT_CONFIG="$work/apt.conf" LC_ALL=C
apt-get update > "$work/update.log" 2>&1 || { cat "$work/update.log"; exit 1; }
PYTHONPATH="$root" /usr/bin/python3 -B - <<'PY'
from libdebstall.dependencies import DependencyCache

cache = DependencyCache()
expected = {
    "debstall-test-installed>=4": "installed",
    "debstall-test-installed>4.0": "unsatisfied",
    "debstall-test-virtual=2.0": "installed",
    "debstall-test-virtual>=3": "unsatisfied",
    "debstall-test-unversioned": "installed",
    "debstall-test-unversioned>=1": "unsatisfied",
    "debstall-test-foreign": "installed",
    "debstall-test-foreign:native": "missing",
    "debstall-test-same:i386>=3": "available",
    "debstall-test-same": "missing",
    "debstall-test-available": "available",
    "debstall-test-all:i386": "available",
    "debstall-test-allowed:any": "available",
    "debstall-test-same:any": "missing",
    "debstall-test-absent": "missing",
}
for dependency, status in expected.items():
    actual = cache.status(dependency)
    assert actual == status, (dependency, actual, status)
assert cache.choose(["debstall-test-available", "debstall-test-virtual=2.0"]) == "debstall-test-virtual=2.0"
assert cache.choose(["debstall-test-absent", "debstall-test-available"]) == "debstall-test-available"
assert cache.installed_size("debstall-test-installed") == 64 * 1024
assert cache.installed_size("debstall-test-absent") is None
PY

mkdir -p "$work/upgrade/DEBIAN"
cat > "$work/upgrade/DEBIAN/control" <<'CONTROL'
Package: debstall-test-installed
Maintainer: Test <test@example.invalid>
Architecture: amd64
Version: 4.1
Description: Local upgrade fixture
CONTROL
dpkg-deb --build --root-owner-group "$work/upgrade" "$work/upgrade.deb" > /dev/null
PYTHONPATH="$root" /usr/bin/python3 -B - "$work/upgrade.deb" <<'PY'
import sys
from libdebstall.apt_backend import preview_apt

preview = preview_apt(("--no-remove", "install", sys.argv[1]))
assert "Inst debstall-test-installed [4.0] (4.1" in preview, preview
PY

[[ $(/usr/bin/python3 -IB "$root/libdebstall/planning_adapter.py" dependency-status 'debstall-test-virtual=2.0') == installed ]]
[[ $(/usr/bin/python3 -IB "$root/libdebstall/planning_adapter.py" installed-size debstall-test-installed) == '65536 B' ]]
stacktrace() { :; }
fancy_message() { :; }
source "$root/misc/scripts/version-constraints.sh"
source <(sed -n '/^function check_apt_dep() {$/,/^}$/p' "$root/misc/scripts/build.sh")
source <(sed -n '/^function check_opt_dep() {$/,/^}$/p' "$root/misc/scripts/build.sh")
source <(sed -n '/^function check_builddepends() {$/,/^}$/p' "$root/misc/scripts/fetch-sources.sh")
SCRIPTDIR="$root" PACDIR="$work/recipe" pacname=fixture DEBSTALL_INSTALL=1
BLUE= CYAN= GREEN= NC= RED= YELLOW=

check_apt_dep 'debstall-test-virtual=2.0'
grep -Fxq 'debstall-test-virtual=2.0' "$PACDIR-deps-$pacname"
check_apt_dep 'debstall-test-virtual>=3'
grep -Fxq 'debstall-test-virtual>=3' "$PACDIR-not-satisfied-deps-$pacname"
check_opt_dep 'debstall-test-available: Optional tool'
grep -Fxq 'debstall-test-available: Optional tool' "$PACDIR-suggested-optdeps-$pacname"
check_builddepends 'debstall-test-same:i386>=3' builddepends
grep -Fxq 'debstall-test-same:i386>=3' "$PACDIR-needed-builddepends-$pacname"
[[ $(dep_const.get_pipe 'debstall-test-available | debstall-test-virtual=2.0') == debstall-test-virtual=2.0 ]]

printf '%s\n' 'PASS: real APT cache, local package upgrades and build helpers'

#!/bin/bash
set -euo pipefail
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
source "$root/apps/makedebpkg/lib/dkms.sh"
(
    apt_options=(-t trixie-backports)
    apt-cache() {
        [[ $* == '-t trixie-backports show --no-all-versions debhelper' ]]
        printf 'Package: debhelper\nProvides: debhelper-compat (= 12),\n debhelper-compat (= 14), debhelper-compat (= 13)\nDescription: experimental debhelper-compat (= 99)\n'
    }
    makedepends=()
    resolve_dkms_makedepends
    [[ ${makedepends[*]} == 'debhelper-compat (= 14) dh-sequence-dkms' ]]
    resolve_dkms_makedepends
    [[ ${#makedepends[@]} == 2 ]]
    makedepends=(pkg-config)
    resolve_dkms_makedepends
    [[ ${makedepends[*]} == 'debhelper-compat (= 14) pkg-config dh-sequence-dkms' ]]
    apt-cache() { return 99; }
    makedepends=('debhelper-compat (= 12)' 'dh-sequence-dkms (>= 3.0)')
    resolve_dkms_makedepends
    [[ ${makedepends[*]} == 'debhelper-compat (= 12) dh-sequence-dkms (>= 3.0)' ]]
    apt-cache() { printf 'Package: debhelper\nDescription: no compatibility providers\n'; }
    makedepends=(debhelper-compat)
    if resolve_dkms_makedepends 2>/dev/null; then exit 1; fi
)
printf '%s\n' 'PASS: target debhelper compatibility, folded Provides, backports policy and explicit levels'
if ! command -v dpkg >/dev/null; then
    printf '%s\n' 'SKIP: Debian dpkg is needed for the DKMS packaging test'
    exit 0
fi
source "$root/apps/makedebpkg/lib/git-source.sh"
source "$root/apps/makedebpkg/lib/debian-source.sh"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/upstream/debian" "$work/upstream/configs" "$work/build" "$work/recipe/firmware"
printf 'firmware payload\n' > "$work/recipe/firmware/example.bin"
printf 'This upstream packaging must be ignored\n' > "$work/upstream/debian/control"
printf 'blacklist example\n' > "$work/upstream/configs/module.conf"
printf '/* module source */\n' > "$work/upstream/debian-helper.c"
cat > "$work/upstream/dkms.conf" <<'CONF'
PACKAGE_NAME="upstream-name"
PACKAGE_VERSION="upstream-version"
BUILT_MODULE_NAME[0]="example"
MAKE[0]="make TARGET=${kernelver}"
AUTOINSTALL="yes"
CONF
printf 'all:\n\tfalse\n' > "$work/upstream/Makefile"
git -C "$work/upstream" init -q
git -C "$work/upstream" add .
git -C "$work/upstream" -c user.name=Test -c user.email=test@example.invalid commit -qm fixture
# Run the helper as the test user while retaining real Git and packaging operations.
runuser() { [[ $1 == -u && $2 == nobody && $3 == -- ]]; shift 3; "$@"; }
chown() { :; }
cd "$work/build"
debscript_source="$work/upstream"
debscript_branch=''
target_suite=trixie
prepare_git_source
[[ ! -e source/debian && ! -e source/.git ]]
pkgbase=example-source
pkgname=(example-dkms)
debscript_dkms_name=example
debscript_dkms_config=''
debscript_files=('configs/module.conf:/usr/lib/modprobe.d/example.conf')
debscript_local_files=('firmware/example.bin:/usr/lib/firmware/example.bin')
debscript_dkms_sources=(Makefile debian-helper.c)
recipe_dir="$work/recipe"
debian_runtime=(example-dkms)
makedepends=()
apt_options=()
depends=(dkms)
generate_dkms_source
append_debscript_dependencies
grep -Fxq 'Source: example-source' source/debian/control
grep -Fxq 'Package: example-dkms' source/debian/control
head -n 1 source/debian/changelog | grep -Fxq "example-source ($git_version) trixie; urgency=medium"
! grep -Rq 'upstream packaging' source/debian
[[ ${makedepends[0]} =~ ^debhelper-compat\ \(=\ [0-9]+\)$ ]]
grep -Fxq "Build-Depends: ${makedepends[0]}, dh-sequence-dkms" source/debian/control
grep -Fxq 'Depends: ${misc:Depends}, dkms' source/debian/control
grep -Fxq 'PACKAGE_NAME="example"' source/debian/example-dkms.dkms
grep -Fxq 'PACKAGE_VERSION="#MODULE_VERSION#"' source/debian/example-dkms.dkms
grep -Fxq 'MAKE[0]="make TARGET=${kernelver}"' source/debian/example-dkms.dkms
[[ $(cat source/VERSION) == "$git_version" ]]
make -s -C source -f debian/rules override_dh_install
staged="source/debian/example-dkms/usr/src/example-$git_version"
[[ -f $staged/Makefile && -f $staged/VERSION && ! -e $staged/debian && ! -e $staged/.git ]]
[[ -f $staged/debian-helper.c ]]
cmp source/configs/module.conf source/debian/example-dkms/usr/lib/modprobe.d/example.conf
cmp "$work/recipe/firmware/example.bin" source/debian/example-dkms/usr/lib/firmware/example.bin
[[ ! -e $staged/firmware/example.bin ]]
printf '%s\n' 'PASS: DKMS packaging ignores upstream Debian metadata, consumes recipe dependencies and stages sources and auxiliary files'

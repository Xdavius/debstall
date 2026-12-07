#!/bin/bash
set -eo pipefail
stacktrace() {
    local status=$?
    if ((status != 0)) && [[ ${ignore_stack:-false} != true ]]; then
        printf 'Unexpected dependency helper error: %s\n' "$status" >&2
        exit "$status"
    fi
}
scripts="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../misc/scripts" && pwd)"
source "$scripts/version-constraints.sh"
eval "$(sed -n '/^function update_runtime_depends() {$/,/^}$/p' "$scripts/build.sh")"
eval "$(sed -n '/^function deblog() {$/,/^}$/p' "$scripts/build.sh")"
eval "$(sed -n '/^function array.contains() {$/,/^}$/p' "$scripts/../../debstall")"
sudo() { command "$@"; }
work_test=$(mktemp -d)
trap 'rm -rf -- "$work_test"' EXIT
STAGEDIR="$work_test"
pacname=example
mkdir -p "$STAGEDIR/$pacname/DEBIAN"
control="$STAGEDIR/$pacname/DEBIAN/control"
printf 'Package: example\nDepends: libdrm2, optional-tool | alternative, local-prerequisite\n' > "$control"
depends=(libdrm2 'libc6>=2.38' 'libspdlog1.15>=1:1.15.2')
update_runtime_depends
update_runtime_depends
[[ $(grep -c '^Depends:' "$control") == 1 ]]
grep -Fxq 'Depends: libdrm2, optional-tool | alternative, local-prerequisite, libc6 (>= 2.38), libspdlog1.15 (>= 1:1.15.2)' "$control"
depends=()
update_runtime_depends
grep -Fq 'optional-tool | alternative' "$control"
printf 'Depends: compiler\nConflicts: \nPackage: example\n' > "$control"
depends=('libc6>=2.38')
update_runtime_depends
[[ $(head -n 1 "$control") == 'Depends: compiler, libc6 (>= 2.38)' ]]
rm -f -- "$control"
depends=('libc6>=2.38')
update_runtime_depends
grep -Fxq 'Depends: libc6 (>= 2.38)' "$control"

# Preserve Debian's generated dependency syntax when merging it into the package.
auto_runtime_depends='libstdc++6 (>= 11), libgcc-s1 (>= 3.0)'
update_runtime_depends
grep -Fxq 'Depends: libc6 (>= 2.38), libstdc++6 (>= 11), libgcc-s1 (>= 3.0)' "$control"
printf '%s\n' 'PASS: final ABI dependencies added once; selected optional/pacdeps retained'

# Rust's compiler looks up shared libraries staged separately from its payload.
eval "$(sed -n '/^function collect_auto_depends() ($/,/^)/p' "$scripts/build.sh")"
pkgdir="$STAGEDIR/$pacname"
srcdir="$work_test/source"
private_libdirs=("_rust-stage/usr/lib")
mkdir -p "$pkgdir/usr/bin" "$srcdir/${private_libdirs[0]}"
touch "$pkgdir/usr/bin/rustc"
readelf() { printf '%s\n' '(NEEDED)'; }
dpkg-shlibdeps() {
    [[ $# == 4 && $1 == -O && $2 == --ignore-missing-info &&
        $3 == "-l$srcdir/${private_libdirs[0]}" && $4 == "-e$pkgdir/usr/bin/rustc" ]] || return 1
    printf '%s\n' 'shlibs:Depends=libc6 (>= 2.38)'
}
[[ $(collect_auto_depends) == 'libc6 (>= 2.38)' ]]
printf '%s\n' 'PASS: dependency scan searches the declared private library directory'

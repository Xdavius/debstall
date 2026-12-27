#!/bin/bash
set -euo pipefail
root=$(cd -- "${BASH_SOURCE[0]%/*}/.." && pwd)
recipe_dir="$root/../makedebpkg-recipes/packages/debian-fastforward-repo"
if [[ ! -r $recipe_dir/debian-fastforward-repo.pacscript || ! -r $root/apps/makedebpkg/scripts/package-repository.sh ]]; then
    printf '%s\n' 'SKIP: the legacy Bash builder and Fast Forward Pacscript are needed'
    exit 0
fi
source "$root/apps/makedebpkg/scripts/package-repository.sh"
source "$recipe_dir/debian-fastforward-repo.pacscript"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
for ((index=0; index<${#source[@]}; index++)); do
    printf '%s  %s\n' "${sha256sums[index]}" "$recipe_dir/${source[index]}" | sha256sum --check >/dev/null
done
srcdir=$recipe_dir
pkgdir="$work/tree"
package
apt_repo_write_package "$pkgname" "$pkgdir" "$srcdir" all
source_file="$pkgdir/etc/apt/sources.list.d/$pkgname.sources"
preference="$pkgdir/etc/apt/preferences.d/$pkgname.pref"
grep -Fxq "Suites: $apt_repo_suite" "$source_file"
grep -Fxq 'Components: main contrib non-free non-free-firmware' "$source_file"
[[ $(grep -c '^Pin-Priority: 100$' "$preference") == 4 ]]
for suite in $apt_repo_suite; do
    grep -Fxq "Pin: release n=$suite" "$preference"
done
[[ $(stat -c '%a' "$preference") == 644 ]]
[[ $(stat -c '%a' "$pkgdir/usr/share/keyrings/$pkgname.gpg") == 644 ]]
printf '%s\n' 'PASS: Fast Forward checksums, four suites, priority 100 and readable configuration files'

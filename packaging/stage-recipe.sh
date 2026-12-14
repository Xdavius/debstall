#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

if (($# < 1 || $# > 2)); then
    printf 'Usage: bash packaging/stage-recipe.sh OUTPUT [REVISION]\n' >&2
    exit 2
fi
checkout="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
output="$(realpath -m -- "$1")"
parent="$(dirname -- "$output")"
revision="${2:-1}"
version="$(sed -nE 's/^version_number="([^"]+)"$/\1/p' "$checkout/debstall")"
if [[ ! $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ || ! $revision =~ ^[1-9][0-9]*$ ]]; then
    printf 'Expected a semantic client version and a positive package revision.\n' >&2
    exit 2
fi
if [[ -e $output || -L $output || ! -d $parent ]]; then
    printf 'Expected a new output directory with an existing parent directory.\n' >&2
    exit 2
fi

work="$(mktemp -d -- "$parent/.debstall-recipe.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
debian_version="${version}+debstall${revision}"
tree="$work/debstall-$debian_version"
mkdir -- "$tree" "$work/recipe"
cp -a -- "$checkout/"{debstall,bin,cli,libdebstall,misc,LICENSE} "$tree/"
cp -a -- "$checkout/packaging/debian" "$tree/debian"
find "$tree" -type d -name __pycache__ -prune -exec rm -rf -- {} +
build_date="$(date -Ru -d "@${SOURCE_DATE_EPOCH:-$(date +%s)}")"
cat > "$tree/debian/changelog" <<EOF
debstall ($debian_version) trixie; urgency=medium

  * Build the Debstall engine and command-line frontend.

 -- Debstall <debstall@localhost>  $build_date
EOF
(cd -- "$work" && dpkg-source -Zxz -b "${tree##*/}")
dsc="debstall_$debian_version.dsc"
archive="debstall_$debian_version.tar.xz"
mv -- "$work/$dsc" "$work/$archive" "$work/recipe/"
sed -e "s/@VERSION@/$version/g" -e "s/@REVISION@/$revision/g" -e "s/@DSC@/$dsc/g" \
    -e "s/@DEBIAN_VERSION@/$debian_version/g" \
    "$checkout/packaging/debstall.pacscript.in" > "$work/recipe/debstall.pacscript"
printf '%s\n' "$dsc" "$archive" > "$work/recipe/.debstall-files"
cat > "$work/recipe/.SRCINFO" <<EOF
pkgbase = debstall
    pkgver = $version
    pkgrel = $revision
    debian_version = $debian_version
    pkgdesc = Debstall engine and command-line frontend
    arch = all
    compatible = debian:trixie

pkgname = debstall
pkgname = python3-debstall
EOF
mv -nT -- "$work/recipe" "$output"
if [[ -d $work/recipe ]]; then
    printf 'The output directory already exists.\n' >&2
    exit 1
fi

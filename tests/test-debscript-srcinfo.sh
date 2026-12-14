#!/bin/bash
set -euo pipefail
if ! command -v dpkg-parsechangelog >/dev/null || [[ ! -f /usr/share/distro-info/debian.csv ]]; then
    printf '%s\n' 'SKIP: Debian source tools and distro-info-data are needed for the metadata test'
    exit 0
fi
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
source "$root/apps/makedebpkg/lib/debscript.sh"
source "$root/apps/makedebpkg/lib/debian-source.sh"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
touch "$work/example.dsc"
cat > "$work/example.debscript" <<'RECIPE'
pkgbase = "example-suite"
pkgname = ["example-lib", "example-tools"]
pkgdesc = "Example library"
url = "https://example.invalid"
license = ["MIT"]
maintainer = ["Example Maintainer <maintainer@example.invalid>"]
repology = ["project: example"]
source = "example.dsc"
arch = ["any"]
makedepends = ["pkg-config"]
depends = ["libc6>=2.36"]
provides = ["example-api=1.0"]
RECIPE
cat > "$work/changelog" <<'CHANGELOG'
example-native (1.2-3) unstable; urgency=medium

  * Test native source metadata.

 -- Example Maintainer <maintainer@example.invalid>  Mon, 14 Dec 2026 12:00:00 +0100
CHANGELOG
read_debscript "$work/example.debscript"
target_arch=amd64
source /dev/stdin <<< "$(write_debscript_recipe)"
write_debian_srcinfo "$work/changelog" "$work/metadata"
metadata="$work/metadata/.SRCINFO"
grep -Fxq 'pkgbase = example-suite' "$metadata"
[[ $(grep -c '^pkgname = ' "$metadata") == 2 ]]
grep -Fxq 'pkgname = example-lib' "$metadata"
grep -Fxq 'pkgname = example-tools' "$metadata"
for expected in 'debian_source_package = example-native' 'debian_version = 1.2-3' \
    'pkgdesc = Example library' 'url = https://example.invalid' 'license = MIT' \
    'maintainer = Example Maintainer <maintainer@example.invalid>' 'repology = project: example' \
    'makedepends = pkg-config' 'depends = libc6>=2.36' 'provides = example-api=1.0'; do
    grep -Fq "$expected" "$metadata"
done
printf '%s\n' 'PASS: split pacscript metadata, native Debian source identity and shared fields in SRCINFO'

#!/bin/bash
set -euo pipefail
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
source "$root/apps/makedebpkg/lib/debian-source.sh"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/source/debian"
cd "$work"
cat > source/debian/control <<'CONTROL'
# Source metadata
Source: example
Build-Depends: debhelper-compat (= 13),
 dh-sequence-dkms,
 gcc (>= 12)
Maintainer: Example <example@example.invalid>

Package: example
Architecture: all
Depends: ${misc:Depends},
 libc6 (>= 2.36)
Description: Example source
 A multiline description.

Package: example-tools
Architecture: all
Description: Extra tools
CONTROL
makedepends=('debhelper-compat (= 13)' dh-sequence-dkms make)
depends=(dkms 'libc6>=2.36')
provides=('example-api=1.0')
conflicts=('old-example<2.0')
breaks=() replaces=() recommends=('tool>=1.0 | other-tool') suggests=(extra-tool) enhances=()
maintainer=('Example Maintainer <maintainer@example.invalid>' 'Other Maintainer <other@example.invalid>')
url=https://example.invalid
pkgdesc=$'Updated description\nLong description.\n\nAnother paragraph.'
append_debscript_dependencies
cp source/debian/control first.control
append_debscript_dependencies
cmp first.control source/debian/control
grep -Fxq 'Build-Depends: debhelper-compat (= 13), dh-sequence-dkms, gcc (>= 12), make' first.control
grep -Fxq 'Depends: ${misc:Depends}, libc6 (>= 2.36), dkms' first.control
grep -Fxq 'Depends: dkms, libc6 (>= 2.36)' first.control
grep -Fxq 'Maintainer: Example Maintainer <maintainer@example.invalid>' first.control
grep -Fxq 'Uploaders: Other Maintainer <other@example.invalid>' first.control
grep -Fxq 'Homepage: https://example.invalid' first.control
[[ $(grep -cE '^Provides: example-api \(= 1.0\)$' first.control) == 2 ]]
grep -Fxq 'Conflicts: old-example (<< 2.0)' first.control
grep -Fxq 'Recommends: tool (>= 1.0) | other-tool' first.control
grep -Fxq 'Description: Updated description' first.control
grep -Fxq ' Long description.' first.control
grep -Fxq ' .' first.control
grep -Fxq ' Another paragraph.' first.control
printf '%s\n' 'PASS: dependency merge preserves stanzas and substvars, handles folded fields and deduplicates relations'

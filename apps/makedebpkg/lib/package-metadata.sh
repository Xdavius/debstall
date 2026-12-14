#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

archive="$1"
recipe="$2"
id="$3"
catalog="$4"
kind="$5"
selection="${6:-}"
dependencies="${7:-}"
masks="${8:-}"
[[ $archive == /*.deb && -f $archive && ! -L $archive ]]
package_pattern='^[a-z0-9][a-z0-9+.-]*$'
[[ $recipe =~ $package_pattern && $id =~ $package_pattern ]]
[[ $kind == host || $kind == isolated || $kind == repository ]]
[[ ! $catalog || $catalog =~ ^(https?://|file:/)[-a-zA-Z0-9._:/~+%]+$ ]]
[[ ! $selection || $kind == repository ]]
read -ra packages <<< "$selection $dependencies $masks"
for spec in "${packages[@]}"; do
    [[ $spec =~ ^[a-z0-9][a-z0-9+.-]*(:[a-z0-9][a-z0-9-]*)?$ ]]
done
work="$(mktemp -d -- "${archive%/*}/.debstall-control.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
dpkg-deb --raw-extract "$archive" "$work/tree"
control="$work/tree/DEBIAN/control"
awk '
    /^[^[:blank:]]/ {
        omit = (tolower($0) ~ /^x-debstall-(recipe|package|catalog|kind|selected-packages|recipe-depends|masks):/)
    }
    !omit && NF { print }
    !omit && /^[[:blank:]]/ && !NF { print }
' "$control" > "$work/control"
{
    printf 'X-Debstall-Recipe: %s\nX-Debstall-Package: %s\nX-Debstall-Kind: %s\n' "$recipe" "$id" "$kind"
    if [[ $catalog ]]; then printf 'X-Debstall-Catalog: %s\n' "$catalog"; fi
    if [[ $selection ]]; then printf 'X-Debstall-Selected-Packages: %s\n' "$selection"; fi
    if [[ $dependencies ]]; then printf 'X-Debstall-Recipe-Depends: %s\n' "$dependencies"; fi
    if [[ $masks ]]; then printf 'X-Debstall-Masks: %s\n' "$masks"; fi
} >> "$work/control"
cat "$work/control" > "$control"
dpkg-deb --build "$work/tree" "$work/package.deb" >&2
chmod --reference="$archive" "$work/package.deb"
mv -fT -- "$work/package.deb" "$archive"

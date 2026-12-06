#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Return: recipe, metadata file, package name and recorded version. Read the
# required fields as data so listing or planning never executes metadata.
function package_group_metadata() {
    local file key value name base binary version
    for file in "$METADIR"/*; do
        [[ -f $file && ! -L $file ]] || continue
        name='' base='' binary='' version=''
        while IFS='=' read -r key value; do
            [[ $value == '"'*'"' ]] || continue
            value="${value:1:-1}"
            case "$key" in
                _name) name="$value" ;;
                _pkgbase) base="$value" ;;
                _gives) binary="$value" ;;
                _version) version="$value" ;;
            esac
        done < "$file"
        binary="${binary:-$name}"
        base="${base:-$name}"
        local package_pattern='^[a-z0-9][a-z0-9+.-]*$' version_pattern='^[0-9][a-zA-Z0-9:.+~_-]*$'
        [[ $name == "${file##*/}" && $name =~ $package_pattern && $base =~ $package_pattern &&
            $binary =~ $package_pattern && $version =~ $version_pattern ]] || continue
        printf '%s\t%s\t%s\t%s\n' "$base" "$name" "$binary" "$version"
    done
}

# Match the version recorded by Pacstall against dpkg. A Debian replacement
# can still have stale Pacstall metadata. Do not list or remove it as ours.
function package_group_members() {
    local base id binary version architecture status spec installed_rows
    local -A installed=()
    installed_rows="$(dpkg-query -W -f='${Package}\t${Architecture}\t${Version}\t${db:Status-Status}\n')" || return 1
    while IFS=$'\t' read -r binary architecture version status; do
        [[ $status == installed ]] || continue
        spec="$binary"
        [[ $architecture == all ]] || spec+=":$architecture"
        installed["$binary|$version"]+="$spec "
    done <<< "$installed_rows"
    while IFS=$'\t' read -r base id binary version; do
        for spec in ${installed["$binary|$version"]:-}; do
            printf '%s\t%s\t%s\t%s\n' "$base" "$id" "$spec" "$version"
        done
    done < <(package_group_metadata)
}

function package_group_list() {
    local base id package version members previous=''
    members="$(package_group_members)" || return 1
    members="$(LC_ALL=C sort -u <<< "$members")" || return 1
    while IFS=$'\t' read -r base id package version; do
        [[ -n $base ]] || continue
        if [[ $base != "$previous" ]]; then
            printf '%s\n' "$base"
            previous="$base"
        fi
        printf '  %s  %s\n' "$package" "$version"
    done <<< "$members"
    [[ -n $previous ]]
}

function package_group_distro_versions() {
    # Python APT exposes the archive origin of each available version. Using
    # Candidate alone would just select the installed Pacstall version again.
    python3 - "$@" <<'PY'
import sys
from functools import cmp_to_key
from collections import defaultdict
from platform import freedesktop_os_release

try:
    import apt
    import apt_pkg
except ImportError:
    sys.exit('Restoring distribution versions requires python3-apt.')

release = freedesktop_os_release()
distro = release.get('ID')
codename = release.get('VERSION_CODENAME')
if distro not in ('debian', 'ubuntu') or not codename:
    sys.exit('Distribution version restore currently supports Debian and Ubuntu.')
origins = {'Debian', 'Debian-Security'} if distro == 'debian' else {'Ubuntu'}
codenames = {codename, f'{codename}-updates', f'{codename}-security'}
archives = {codename, f'{codename}-updates', f'{codename}-security'}
cache = apt.Cache()
versions = defaultdict(list)
for spec in sys.argv[1:]:
    if spec not in cache:
        sys.exit(f'No APT entry for {spec}.')
    available = {v.version for v in cache[spec].versions if v.downloadable and any(
        o.trusted and o.origin in origins and o.codename in codenames
        and (distro != 'ubuntu' or o.archive in archives)
        for o in v.origins
    )}
    if not available:
        sys.exit(f'No version from {distro} {codename} is available for {spec}.')
    versions[spec.split(':', 1)[0]].append((spec, available))

# Co-installed Debian multiarch binaries must be restored to the same version.
targets = []
for name, variants in versions.items():
    common = set.intersection(*(available for _, available in variants))
    if not common:
        sys.exit(f'No common distribution version for the installed architectures of {name}.')
    version = max(common, key=cmp_to_key(apt_pkg.version_compare))
    targets.extend(f'{spec}={version}' for spec, _ in variants)
print('\n'.join(targets))
PY
}

function package_group_remove() {
    local requested="$1" restore="$2" dry_run="$3"
    local base id spec version is_group=0 resolved plan action removed rest members
    local -a packages=() targets=() command=() confirmation=()
    local -A seen=() permitted=() entries=() remaining=()
    members="$(package_group_members)" || return 1
    while IFS=$'\t' read -r base id spec version; do
        [[ $base == "$requested" || $id == "$requested" ]] || continue
        [[ $base != "$requested" || $base == "$id" ]] || is_group=1
        entries["$id"]=1
        [[ ! ${seen[$spec]:-} ]] || continue
        seen["$spec"]=1
        packages+=("$spec")
    done <<< "$members"
    if ((${#packages[@]} == 0)); then
        fancy_message error $"%s is not installed" "$requested"
        return 1
    fi

    if ((is_group && !restore && !dry_run)) && [[ -t 0 && ${DISABLE_PROMPTS:-no} != yes ]]; then
        if resolved="$(package_group_distro_versions "${packages[@]}")"; then
            ask $"Restore the distribution versions of %s instead of removing the packages?" "$requested" Y
            restore="${answer:-0}"
        fi
    fi
    if ((restore)); then
        if [[ -z ${resolved:-} ]]; then
            resolved="$(package_group_distro_versions "${packages[@]}")" || return 1
        fi
        mapfile -t targets <<< "$resolved"
        command=(--allow-downgrades --no-remove install "${targets[@]}")
    else
        command=(remove "${packages[@]}")
        for spec in "${packages[@]}"; do permitted["$spec"]=1; done
    fi
    if ! plan="$(LC_ALL=C apt-get -s "${command[@]}")"; then
        printf '%s\n' "$plan" >&2
        return 1
    fi
    printf '%s\n' "$plan"
    if ((is_group || restore)); then
        local native_arch
        native_arch="$(dpkg --print-architecture)" || return 1
        while read -r action removed rest; do
            [[ $action == Remv || $action == Purg ]] && [[ -n $removed ]] || continue
            if ((restore)) || [[ ! ${permitted[$removed]:-} && ! ${permitted[$removed:$native_arch]:-} ]]; then
                printf 'Refusing transaction: APT would remove %s.\n' "$removed" >&2
                return 1
            fi
        done <<< "$plan"
    fi
    ((dry_run)) && return 0
    [[ ${DISABLE_PROMPTS:-no} != yes ]] || confirmation=(-y)
    # The generated postrm clears each Pacstall record and pin after dpkg has
    # replaced or removed the old package. Keep them intact before that point.
    sudo apt-get "${confirmation[@]}" "${command[@]}" || return 1
    # Older packages may lack the cleanup hook. Remove leftover files only
    # for records whose Pacstall version is no longer installed.
    members="$(package_group_members)" || return 1
    while IFS=$'\t' read -r base id spec version; do
        [[ -n $id ]] || continue
        remaining["$id"]=1
    done <<< "$members"
    for id in "${!entries[@]}"; do
        [[ ${remaining[$id]:-} ]] && continue
        sudo rm -f -- "$METADIR/$id" "/etc/apt/preferences.d/${id//./-}-pin" || return 1
    done
}

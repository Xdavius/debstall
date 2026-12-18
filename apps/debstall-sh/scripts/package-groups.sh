#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Return: recipe, metadata file, package name and recorded version. Read the
# required fields as data so listing or planning never executes metadata.
function package_group_metadata() {
    local file key value name base binary version repo_arch
    for file in "$METADIR"/*; do
        [[ -f $file && ! -L $file ]] || continue
        name='' base='' binary='' version='' repo_arch=''
        while IFS='=' read -r key value; do
            [[ $value == '"'*'"' ]] || continue
            value="${value:1:-1}"
            case "$key" in
                _name) name="$value" ;;
                _pkgbase) base="$value" ;;
                _gives) binary="$value" ;;
                _version) version="$value" ;;
                _apt_repo_arch) repo_arch="$value" ;;
            esac
        done < "$file"
        binary="${binary:-$name}"
        base="${base:-$name}"
        local package_pattern='^[a-z0-9][a-z0-9+.-]*$' version_pattern='^[0-9][a-zA-Z0-9:.+~_-]*$'
        [[ $name == "${file##*/}" && $name =~ $package_pattern && $base =~ $package_pattern &&
            $binary =~ $package_pattern && $version =~ $version_pattern ]] || continue
        [[ -z $repo_arch || $repo_arch =~ ^[a-z0-9][a-z0-9-]*$ ]] || continue
        printf '%s\t%s\t%s\t%s\t%s\n' "$base" "$name" "$binary" "$version" "$repo_arch"
    done
}

# Join native tracking fields and repository selections with actual dpkg state.
# Old records only participate if dpkg has no current Debstall owner for them.
function package_group_members() {
    local base id binary version architecture status spec installed_rows repo_arch kind selected native_arch
    local package_pattern='^[a-z0-9][a-z0-9+.-]*$'
    local -A installed=() installed_names=() apt_versions=() apt_specs=() owned=() selected_by=() repositories=()
    native_arch="$(dpkg --print-architecture)" || return 1
    installed_rows="$(dpkg-query -W -f='${Package}|${Architecture}|${Version}|${db:Status-Status}|${X-Debstall-Recipe}|${X-Debstall-Package}|${X-Debstall-Kind}|${X-Debstall-Selected-Packages}\n')" || return 1
    while IFS='|' read -r binary architecture version status base id kind selected; do
        [[ $status == installed && $binary =~ $package_pattern && $architecture =~ ^[a-z0-9][a-z0-9-]*$ ]] || continue
        spec="$binary"
        [[ $architecture == all ]] || spec+=":$architecture"
        installed["$binary|$version"]+="$spec "
        installed_names["$binary"]=1
        apt_versions["$spec"]="$version"
        apt_specs["$binary:$architecture"]="$spec"
        if [[ $base =~ $package_pattern && $id =~ $package_pattern ]]; then
            owned["$spec"]="$base"
            if [[ $kind == repository ]]; then
                repositories["$base"]=1
                selected_by["$base"]="$selected"
            fi
            printf '%s\t%s\t%s\t%s\n' "$base" "$id" "$spec" "$version"
        fi
    done <<< "$installed_rows"
    for base in "${!selected_by[@]}"; do
        for spec in ${selected_by[$base]}; do
            [[ $spec =~ ^[a-z0-9][a-z0-9+.-]*(:[a-z0-9][a-z0-9-]*)?$ ]] || continue
            if [[ ! ${apt_versions[$spec]:-} ]]; then
                if [[ $spec != *:* ]]; then
                    spec+=":$native_arch"
                elif [[ $spec == *:"$native_arch" ]]; then
                    spec="${spec%%:*}"
                fi
            fi
            [[ ${apt_versions[$spec]:-} && ! ${owned[$spec]:-} ]] || continue
            owned["$spec"]="$base"
            printf '%s\t%s\t%s\t%s\n' "$base" "${spec%%:*}" "$spec" "${apt_versions[$spec]}"
        done
    done
    while IFS=$'\t' read -r base id binary version repo_arch; do
        if [[ $repo_arch ]]; then
            [[ ${installed_names[$base]:-} && ! ${repositories[$base]:-} ]] || continue
            spec="${apt_specs[$binary:$repo_arch]:-}"
            [[ $spec && ! ${owned[$spec]:-} ]] || continue
            printf '%s\t%s\t%s\t%s\n' "$base" "$id" "$spec" "${apt_versions[$spec]}"
            continue
        fi
        for spec in ${installed["$binary|$version"]:-}; do
            [[ ! ${owned[$spec]:-} ]] || continue
            printf '%s\t%s\t%s\t%s\n' "$base" "$id" "$spec" "$version"
        done
    done < <(package_group_metadata)
}

function package_group_flat() {
    local members names
    members="$(package_group_members)" || return 1
    [[ $members ]] || return 1
    names="$(cut -f2 <<< "$members")" || return 1
    LC_ALL=C sort -u <<< "$names"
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

function package_group_resolve() {
    local requested="$1" rows base id spec version
    if [[ -v package_group_snapshot ]]; then
        rows="$package_group_snapshot"
    else
        rows="$(package_group_members)" || return 1
    fi
    while IFS=$'\t' read -r base id spec version; do
        [[ $id && ( $id == "$requested" || $spec == "$requested" ) ]] || continue
        printf '%s\t%s\t%s\t%s\n' "$base" "$id" "$spec" "$version"
    done <<< "$rows"
}

# Fill the fields used by the information and dependency views. Prioritize a
# live package record and fall back to the old file only for a matching version.
function package_group_load() {
    local requested="$1" row spec kind fields want deps masks legacy
    unset _pacstall_depends _pacdeps _name _pkgbase _version _install_date _date _homepage _gives \
        _remoterepo _remotebranch _mask _upgrade _install_size _apt_repo_uri _apt_repo_arch _debian_source_group
    row="$(package_group_resolve "$requested")" || return 1
    [[ $row ]] || return 1
    IFS=$'\t' read -r _pkgbase _name spec _version <<< "$row"
    fields="$(dpkg-query -W -f='${X-Debstall-Kind}|${X-Debstall-Catalog}|${X-Debstall-Recipe-Depends}|${X-Debstall-Masks}|${db:Status-Want}|${Installed-Size}|${Homepage}' -- "$spec")" || return 1
    IFS='|' read -r kind _remoterepo deps masks want _install_size _homepage <<< "$fields"
    _gives="$spec"
    _upgrade=true
    legacy="$METADIR/$_name"
    if [[ ! $kind && -f $legacy && ! -L $legacy ]]; then
        source "$legacy" || return 1
        _gives="$spec"
    else
        read -ra _pacdeps <<< "$deps"
        read -ra _mask <<< "$masks"
        if [[ $(apt-mark showauto "$spec" 2>/dev/null) ]]; then _pacstall_depends=true; fi
    fi
    if [[ $want == hold ]]; then _upgrade=false; fi
    if [[ $_pkgbase == *-repo && $_name != "$_pkgbase" && ! ${_apt_repo_uri:-} ]]; then
        local manifest="$SCRIPTDIR/apt-repositories/$_pkgbase.list"
        if [[ -f $manifest ]]; then read -r _apt_repo_uri < "$manifest" || :; fi
    fi
}

function package_group_distro_versions() {
    # Python APT exposes the archive origin of each available version. Using
    # Candidate alone would just select the installed Debstall version again.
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
    # Keep records and any legacy pins until dpkg has replaced or removed the old package.
    sudo apt-get "${confirmation[@]}" "${command[@]}" || return 1
    # Clean up any remaining metadata and legacy pins for packages APT replaced or removed.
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

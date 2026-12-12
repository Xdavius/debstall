#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function apt_repo_valid_uri() {
    local uri_pattern='^(https?://[[:alnum:].:-]+|file:)/[[:alnum:]_./%+~@-]*$'
    [[ $1 =~ $uri_pattern ]]
}

function apt_repo_write_package() (
    local recipe="$1" staging="$2" sources="$3" architecture="$4"
    local uri="${apt_repo_url:-}" key="${apt_repo_key:-}" suite="${apt_repo_suite:-/}"
    local name label entry component source_file keyring manifest
    local package_pattern='^[a-z0-9][a-z0-9+.-]+$'
    local -a entries=()
    local -A offered=()

    if [[ ! $recipe =~ $package_pattern || $recipe != *-repo ]]; then
        printf 'APT repository recipes must have a package name ending in -repo.\n' >&2
        return 1
    fi
    if ! apt_repo_valid_uri "$uri"; then
        printf 'Set apt_repo_url to a valid APT repository URL in %s.\n' "$recipe" >&2
        return 1
    fi
    if [[ ! $key =~ ^[[:alnum:]_+-][[:alnum:]_.+-]*\.(gpg|asc)$ ||
        ! -s "$sources/$key" || -L "$sources/$key" ]]; then
        printf 'Set apt_repo_key to a downloaded .gpg or .asc key file in %s.\n' "$recipe" >&2
        return 1
    fi
    if [[ $suite != / && $suite != ./ &&
        ( ! $suite =~ ^[[:alnum:]][[:alnum:]_./+-]*$ || $suite == *..* ) ]]; then
        printf 'Invalid apt_repo_suite in %s: %s\n' "$recipe" "$suite" >&2
        return 1
    fi
    if [[ $suite == */ && -n ${apt_repo_components[*]:-} ||
        $suite != */ && -z ${apt_repo_components[*]:-} ]]; then
        printf 'Declare apt_repo_components for a named suite, and omit it for an exact-path suite.\n' >&2
        return 1
    fi
    for component in "${apt_repo_components[@]}"; do
        if [[ ! $component =~ ^[[:alnum:]][[:alnum:]_.+/-]*$ || $component == *..* ]]; then
            printf 'Invalid APT component in %s: %s\n' "$recipe" "$component" >&2
            return 1
        fi
    done
    for entry in "${apt_repo_packages[@]}"; do
        name="${entry%%:*}"
        label=''
        if [[ $entry == *:* ]]; then
            label="${entry#*:}"
            label="${label#"${label%%[![:blank:]]*}"}"
        fi
        if [[ ! $name =~ $package_pattern || $name == "$recipe" ||
            ${offered[$name]+yes} || $label == *[[:cntrl:]]* ]]; then
            printf 'Invalid or duplicate apt_repo_packages entry in %s: %s\n' "$recipe" "$entry" >&2
            return 1
        fi
        offered[$name]=1
        entries+=("$name"$'\t'"$label")
    done

    source_file="$staging/etc/apt/sources.list.d/$recipe.sources"
    keyring="/usr/share/keyrings/$recipe.${key##*.}"
    manifest="$staging/usr/share/debstall/apt-repositories/$recipe.list"
    for entry in "$source_file" "$staging$keyring" "$manifest"; do
        if [[ -e $entry || -L $entry ]]; then
            printf 'The recipe already provides %s.\n' "${entry#"$staging"}" >&2
            return 1
        fi
    done

    umask 022
    install -Dm644 -- "$sources/$key" "$staging$keyring" || return 1
    install -d -- "${source_file%/*}" "${manifest%/*}" || return 1
    {
        printf 'Types: deb\nURIs: %s\nSuites: %s\n' "$uri" "$suite"
        if [[ -n ${apt_repo_components[*]:-} ]]; then
            printf 'Components:' && printf ' %s' "${apt_repo_components[@]}" && printf '\n'
        fi
        if [[ $architecture != all ]]; then
            printf 'Architectures: %s\n' "$architecture"
        fi
        printf 'Signed-By: %s\n' "$keyring"
    } > "$source_file" || return 1
    {
        printf '%s\n' "$uri"
        if (("${#entries[@]}" > 0)); then
            printf '%s\n' "${entries[@]}"
        fi
    } > "$manifest"
)

function apt_repo_check_replacement() {
    local package_file="$1" previous plan action removed rest
    local -A allowed=()
    shift
    for previous in "$@"; do
        if [[ $previous =~ ^[a-z0-9][a-z0-9+.-]*-repo$ ]]; then
            allowed[$previous]=1
        fi
    done
    if ! plan="$(LC_ALL=C apt-get -s install --reinstall "$package_file" --allow-downgrades)"; then
        printf '%s\n' "$plan" >&2
        return 1
    fi
    while read -r action removed rest; do
        [[ $action == Remv || $action == Purg ]] || continue
        removed="${removed%%:*}"
        if [[ -z $removed || ! ${allowed[$removed]+yes} ]]; then
            printf 'Refusing to replace the repository: APT would remove %s.\n' "$removed" >&2
            return 1
        fi
    done <<< "$plan"
}

function apt_repo_reassign_members() {
    local recipe="$1" previous file temporary
    shift
    for previous in "$@"; do
        [[ $previous =~ ^[a-z0-9][a-z0-9+.-]*-repo$ && $previous != "$recipe" ]] || continue
        if [[ $(dpkg-query -W -f='${db:Status-Status}' "$previous" 2>/dev/null) == installed ]]; then
            continue
        fi
        for file in "$METADIR"/*; do
            [[ -f $file && ! -L $file ]] || continue
            grep -q '^_apt_repo_uri=' "$file" || continue
            grep -Fxq "_pkgbase=\"$previous\"" "$file" || continue
            temporary="$(mktemp "$METADIR/.debstall.XXXXXXXX")" || return 1
            if ! { sed "s/^_pkgbase=.*/_pkgbase=\"$recipe\"/" "$file" > "$temporary" &&
                chmod --reference="$file" "$temporary" && mv -fT -- "$temporary" "$file"; }; then
                rm -f -- "$temporary"
                return 1
            fi
        done
    done
}

function apt_repo_candidates() {
    /usr/bin/python3 - "$@" <<'PY'
import sys
from posixpath import normpath
from urllib.parse import unquote, urlsplit

import apt
import apt_pkg

uri, *names = sys.argv[1:]
source = urlsplit(uri)
prefix = normpath(unquote(source.path or "/")).rstrip("/") + "/"

def from_source(uri):
    candidate = urlsplit(uri)
    return (candidate.scheme == source.scheme and candidate.netloc == source.netloc
            and normpath(unquote(candidate.path)).startswith(prefix))

cache = apt.Cache()
native_arch = apt_pkg.config.find("APT::Architecture")
for name in names:
    if name not in cache:
        continue
    package = cache[name]
    candidates = []
    for version in package.versions:
        if version.policy_priority <= 0 or version.architecture not in (native_arch, "all"):
            continue
        if package.installed and apt_pkg.version_compare(version.version, package.installed.version) < 0:
            continue
        uris = version.uris
        if (uris and all(from_source(uri) for uri in uris)
                and any(origin.trusted and origin.site == (source.hostname or "")
                        for origin in version.origins)):
            candidates.append(version)
    if candidates:
        version = max(candidates, key=lambda version: version.policy_priority)
        print(name, version.version, version.architecture, sep="\t")
PY
}

function apt_repo_select_packages() (
    local recipe="$1" manifest uri name label row version arch spec selection status actual temporary
    shift
    local -a available=() selected=() targets=() confirmation=() requested=("$@")
    local -A offered=() versions=() architectures=() seen=()
    local package_pattern='^[a-z0-9][a-z0-9+.-]+$'
    local version_pattern='^[0-9][a-zA-Z0-9:.+~_-]*$' arch_pattern='^[a-z0-9][a-z0-9-]*$'
    [[ $recipe =~ $package_pattern && $recipe == *-repo ]] || {
        printf $"Expected the name of an installed -repo recipe."$'\n' >&2
        return 1
    }
    manifest="$SCRIPTDIR/apt-repositories/$recipe.list"
    if [[ ! -r $manifest ]] || ! dpkg-query -W -f='${db:Status-Status}\n' "$recipe" 2>/dev/null | grep -Fxq installed; then
        printf $"No package list from an installed repository recipe named %s."$'\n' "$recipe" >&2
        return 1
    fi

    {
        read -r uri
        if ! apt_repo_valid_uri "$uri"; then
            printf $"Invalid APT repository URI in %s."$'\n' "$manifest" >&2
            return 1
        fi
        while IFS=$'\t' read -r name label || [[ -n $name ]]; do
            [[ -z $name || $name == \#* ]] && continue
            if [[ ! $name =~ $package_pattern || $name == "$recipe" || ${offered[$name]+yes} ]]; then
                printf $"Invalid or duplicate package in %s: %s"$'\n' "$manifest" "$name" >&2
                return 1
            fi
            offered[$name]="$label"
            available+=("$name")
        done
    } < "$manifest"

    if (("${#requested[@]}" > 0)); then
        for name in "${requested[@]}"; do
            if [[ ! $name =~ $package_pattern || $name == "$recipe" ]]; then
                printf $"Invalid package selection: %s"$'\n' "$name" >&2
                return 1
            fi
        done
        available=("${requested[@]}")
    elif [[ ${DISABLE_PROMPTS:-no} == yes || ! -t 0 ]]; then
        printf $"Select packages later with debstall --repo-packages %s [package ...]."$'\n' "$recipe"
        if (("${#available[@]}" > 0)); then
            printf $"Packages offered by the recipe: %s"$'\n' "${available[*]}"
        fi
        return 0
    fi

    apt-get -o APT::Update::Error-Mode=any update || return 1
    row="$(apt_repo_candidates "$uri" "${available[@]}")" || return 1
    available=()
    while IFS=$'\t' read -r name version arch; do
        [[ -n $name ]] || continue
        if [[ ! $name =~ $package_pattern || ! $version =~ $version_pattern || ! $arch =~ $arch_pattern ]]; then
            printf $"Invalid candidate metadata for %s."$'\n' "$name" >&2
            return 1
        fi
        available+=("$name")
        versions[$name]="$version"
        architectures[$name]="$arch"
    done <<< "$row"
    if (("${#requested[@]}" == 0)); then
        if (("${#available[@]}" == 0)); then
            printf $"No compatible packages available from %s."$'\n' "$recipe"
            return 0
        fi
        local menu_bold='' menu_choice='' menu_default='' menu_reset=''
        if [[ -t 1 && -z ${NO_COLOR:-} && ${TERM:-} != dumb ]]; then
            menu_bold="${BOLD:-}" menu_choice="${BICyan:-}"
            menu_default="${BIRed:-}" menu_reset="${NC:-}"
        fi
        printf -v label '%b%s%b' "$menu_bold" "$recipe" "$menu_reset"
        printf $"Packages from %s"$'\n' "$label"
        printf '  %b0%b  %s\n' "$menu_default" "$menu_reset" $"Keep only the APT repository"
        for selection in "${!available[@]}"; do
            name="${available[selection]}"
            label="${offered[$name]}"
            if [[ -n $label ]]; then
                label="$(gettext -- "$label")"
            fi
            printf '  %b%d%b  %b%s%b (%s)%s\n' \
                "$menu_choice" "$((selection + 1))" "$menu_reset" \
                "$menu_bold" "$name" "$menu_reset" "${versions[$name]}" "${label:+ — $label}"
        done
        printf '%b%s%b' "$menu_bold" $"Choose package numbers separated by spaces [0]: " "$menu_reset"
        read -ra selected || return 0
        [[ ${selected[*]} != 0 ]] || return 0
        for selection in "${selected[@]}"; do
            if [[ ! $selection =~ ^[1-9][0-9]{0,5}$ ]] || ((selection > ${#available[@]})); then
                printf $"Invalid package selection: %s"$'\n' "$selection" >&2
                return 1
            fi
            requested+=("${available[selection - 1]}")
        done
    fi
    for name in "${requested[@]}"; do
        if [[ ! $name =~ $package_pattern || ! ${versions[$name]+yes} ]]; then
            printf $"%s is unavailable from the trusted APT repository for %s."$'\n' "$name" "$recipe" >&2
            return 1
        fi
        [[ ! ${seen[$name]+yes} ]] || continue
        if [[ -e "$METADIR/$name" || -L "$METADIR/$name" ]] &&
            { [[ -L "$METADIR/$name" ]] || ! grep -Fxq "_pkgbase=\"$recipe\"" "$METADIR/$name"; }; then
            printf $"%s is already tracked by another Debstall recipe."$'\n' "$name" >&2
            return 1
        fi
        seen[$name]=1
        spec="$name"
        [[ ${architectures[$name]} == all ]] || spec+=":${architectures[$name]}"
        targets+=("$spec=${versions[$name]}")
    done
    (("${#targets[@]}" > 0)) || return 0

    [[ ${DISABLE_PROMPTS:-no} != yes ]] || confirmation=(-y)
    apt-get -s --no-remove --reinstall install "${targets[@]}" || return 1
    apt-get "${confirmation[@]}" --no-remove --reinstall install "${targets[@]}" || return 1

    install -d "$METADIR" || return 1
    for name in "${!seen[@]}"; do
        spec="$name"
        [[ ${architectures[$name]} == all ]] || spec+=":${architectures[$name]}"
        row="$(dpkg-query -W -f='${db:Status-Status}\t${Version}\t${Architecture}\n' "$spec")" || return 1
        IFS=$'\t' read -r status actual arch <<< "$row"
        if [[ $status != installed || $actual != "${versions[$name]}" || $arch != "${architectures[$name]}" ]]; then
            printf $"Could not confirm installation of %s=%s."$'\n' "$name" "${versions[$name]}" >&2
            return 1
        fi
        temporary="$(mktemp "$METADIR/.debstall.XXXXXXXX")" || return 1
        if ! { printf '_name="%s"\n_pkgbase="%s"\n_gives="%s"\n_version="%s"\n_apt_repo_arch="%s"\n_apt_repo_uri="%s"\n' \
            "$name" "$recipe" "$name" "$actual" "$arch" "$uri" > "$temporary" &&
            chmod 644 "$temporary" && mv -fT -- "$temporary" "$METADIR/$name"; }; then
            rm -f -- "$temporary"
            return 1
        fi
    done
)

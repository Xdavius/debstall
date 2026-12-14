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
    if ! plan="$(apt_host_artifact preview "$package_file")"; then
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
    /usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" reassign-repo-members "$METADIR" "$@"
}

function apt_repo_candidates() {
    /usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" repo-candidates "$@"
}

function apt_repo_select_packages() (
    local recipe="$1" manifest uri name label row version arch spec interaction
    shift
    local -a available=() targets=() verification=() requested=("$@")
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
    elif [[ ${DISABLE_PROMPTS:-no} == yes ]] || ! declare -F choose_apt_repo_packages >/dev/null; then
        printf $"Select packages later with debstall --repo-packages %s [package ...]."$'\n' "$recipe"
        if (("${#available[@]}" > 0)); then
            printf $"Packages offered by the recipe: %s"$'\n' "${available[*]}"
        fi
        return 0
    fi

    refresh_apt_indexes || return 1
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
        choose_apt_repo_packages "$recipe" available offered versions requested || return 1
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
        verification+=("$name:${architectures[$name]}=${versions[$name]}")
    done
    (("${#targets[@]}" > 0)) || return 0

    interaction=interactive
    [[ ${DISABLE_PROMPTS:-no} != yes ]] || interaction=automatic
    python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" apply "$interaction" strict -- \
        --no-remove --reinstall install "${targets[@]}" || return 1

    local -a privilege=()
    ((EUID == 0)) || privilege=(sudo)
    "${privilege[@]}" /usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" record-group \
        "$METADIR" repo "$recipe" "$uri" "${verification[@]}"
)

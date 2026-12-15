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
    local -a entries=() suites=()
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
    if [[ $suite == *[[:cntrl:]]* ]]; then
        printf 'Invalid control character in apt_repo_suite for %s.\n' "$recipe" >&2
        return 1
    fi
    read -ra suites <<< "$suite"
    ((${#suites[@]})) || return 1
    suite="${suites[*]}"
    for entry in "${suites[@]}"; do
        if [[ $entry != / && $entry != ./ &&
            ( ! $entry =~ ^[[:alnum:]][[:alnum:]_./+-]*$ || $entry == *..* ) ]]; then
            printf 'Invalid apt_repo_suite in %s: %s\n' "$recipe" "$entry" >&2
            return 1
        fi
        if [[ $entry == */ && ( ${#suites[@]} != 1 || -n ${apt_repo_components[*]:-} ) ||
            $entry != */ && -z ${apt_repo_components[*]:-} ]]; then
            printf 'Declare components for named suites. Exact-path suites must be used alone without components.\n' >&2
            return 1
        fi
    done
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

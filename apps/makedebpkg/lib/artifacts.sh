#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function publish_artifacts() (
    local output="$1" format="$2" package name staging identity
    shift 2
    local -a names=()
    local -A published=()
    (($#)) || return 1
    staging="$(mktemp -d -- "$output/.makedebpkg.XXXXXXXX")" || return 1
    trap 'for name in "${!published[@]}"; do
              identity="$(stat -c "%d:%i" -- "$output/$name" 2>/dev/null)" || continue
              if [[ $identity == "${published[$name]}" ]]; then rm -f -- "$output/$name"; fi
          done
          rm -rf -- "$staging"' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    for package; do
        name="${package##*/}"
        [[ -f $package && ! -L $package ]] || fail "Invalid artifact: $name"
        [[ ! -e $output/$name && ! -L $output/$name ]] || fail "Output already exists: $output/$name"
        cp -- "$package" "$staging/$name" || return 1
        names+=("$name")
    done
    for name in "${names[@]}"; do
        published["$name"]="$(stat -c '%d:%i' -- "$staging/$name")" || return 1
        mv -nT -- "$staging/$name" "$output/$name" || return 1
        [[ ! -e $staging/$name ]] || fail "Output already exists: $output/$name"
    done
    published=()
    for name in "${names[@]}"; do
        if [[ $format == print0 ]]; then
            printf '%s\0' "$output/$name"
        else
            printf 'Built %s\n' "$output/$name"
        fi
    done
)

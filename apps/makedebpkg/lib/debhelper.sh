#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

resolve_debhelper_makedepends() {
    local sequence_name="${1:-}"
    local index metadata level dependency compat=false sequence=false
    for dependency in "${makedepends[@]}"; do
        case "${dependency%%[<>= ]*}" in
            debhelper-compat) compat=true ;;
            dh-sequence-dkms) sequence=true ;;
        esac
    done
    if ! $compat; then makedepends=(debhelper-compat "${makedepends[@]}"); fi
    if [[ $sequence_name ]] && ! $sequence; then makedepends+=("$sequence_name"); fi
    for index in "${!makedepends[@]}"; do
        [[ ${makedepends[$index]} == debhelper-compat ]] || continue
        # Target APT options are supplied by the source backend.
        # shellcheck disable=SC2154
        metadata="$(apt-cache "${apt_options[@]}" show --no-all-versions debhelper)" || return 1
        level="$(printf '%s\n' "$metadata" |
            awk '/^Provides:/ { provides=1; print; next } /^[ \t]/ { if (provides) print; next } { provides=0 }' |
            grep -oE 'debhelper-compat \(= [0-9]+\)' |
            sed -E 's/.*= ([0-9]+)\)/\1/' | sort -n | tail -n 1)" || level=''
        [[ $level =~ ^[1-9][0-9]*$ ]] || {
            printf '%s\n' 'Cannot determine a stable debhelper compatibility level from the target APT candidate.' >&2
            return 1
        }
        makedepends[$index]="debhelper-compat (= $level)"
    done
}

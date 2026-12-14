#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function read_build_config() {
    local file="$1" line key value number=0
    local entry='^[[:blank:]]*([A-Z_]+)[[:blank:]]*=[[:blank:]]*(.*)$'
    local ignored='^[[:space:]]*(#.*)?$'
    [[ -f $file && -r $file ]] || fail "Cannot read configuration: $file"

    while IFS= read -r line || [[ $line ]]; do
        number=$((number + 1))
        [[ ! $line =~ $ignored ]] || continue
        [[ $line =~ $entry ]] || fail "$file:$number: expected NAME=value"
        key="${BASH_REMATCH[1]}"
        value="${BASH_REMATCH[2]}"
        value="${value%"${value##*[![:space:]]}"}"
        case "$key" in
            BUILD_CORES)
                [[ ! $value || $value =~ ^[1-9][0-9]*$ ]] ||
                    fail "$file:$number: BUILD_CORES must be a positive integer"
                config_cores="$value"
                ;;
            TMPDIR)
                [[ ! $value || $value == /* ]] ||
                    fail "$file:$number: TMPDIR must be an absolute path"
                config_tmpdir="$value"
                ;;
            SUITE)
                [[ ! $value || $value =~ ^[a-z][a-z0-9-]*$ ]] ||
                    fail "$file:$number: SUITE must be a Debian suite such as trixie"
                config_suite="$value"
                ;;
            *) fail "$file:$number: unknown setting $key" ;;
        esac
    done < "$file"
}

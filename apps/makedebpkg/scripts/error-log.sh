#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function error_log() {
    local code="$1" phase="$2"
    printf 'makedebpkg: %s failed (code %s)\n' "$phase" "$code" >&2
    if [[ ${LOGFILE:-} ]]; then
        printf '[%(%F %T)T] %s (code %s)\n' -1 "$phase" "$code" >> "$LOGFILE"
    fi
}
export -f error_log

#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function repo_version_migration() {
    local installed="$1" candidate="$2"
    [[ $candidate =~ -debstall[0-9]+$ && $installed =~ ^(.+)-pacstall([0-9]+)$ ]] &&
        dpkg --compare-versions "${BASH_REMATCH[1]}-debstall${BASH_REMATCH[2]}" le "$candidate"
}

function repo_version_upgrade_available() {
    local installed="$1" candidate="$2"
    if [[ $candidate =~ -debstall[0-9]+$ && $installed =~ -pacstall[0-9]+$ ]]; then
        repo_version_migration "$installed" "$candidate"
    else
        dpkg --compare-versions "$installed" lt "$candidate"
    fi
}
# vim:set ft=sh ts=4 sw=4 et:

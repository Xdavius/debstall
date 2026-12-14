#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function parse_source_entry() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    unset source_url dest git_branch git_tag git_commit to_location
    local entry="$1"
    source_url="${entry#*::}"
    dest="${entry%%::*}"
    if [[ ${dest} == *"@"* ]]; then
        to_location="${dest#*@}"
        dest="${dest%@*}"
    fi
    if [[ ${entry} != *::* && ${entry} == *#*=* ]] || [[ -z ${dest} ]]; then
        dest="${source_url%%#*}"
        dest="${dest##*/}"
    fi
    case $source_url in
        *#branch=*)
            git_branch="${source_url##*#branch=}"
            source_url="${source_url%%#branch=*}"
            ;;
        *#tag=*)
            git_tag="${source_url##*#tag=}"
            source_url="${source_url%%#tag=*}"
            ;;
        *#commit=*)
            git_commit="${source_url##*#commit=}"
            source_url="${source_url%%#commit=*}"
            ;;
    esac
    source_url="${source_url%%#*}"
    if [[ ${entry} != *::* && ${entry} != *#*=* ]]; then
        source_url="${entry}"
        dest="${source_url##*/}"
    fi
    if [[ ${dest} == *"?"* ]]; then
        dest="${dest%%\?*}"
    fi
}

function calc_git_pkgver() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    unset comp_git_pkgver
    local calc_commit
    if [[ $source_url == git+* ]]; then
        source_url="${source_url#git+}"
    fi
    if [[ -n ${git_branch} ]]; then
        calc_commit="$(git ls-remote -- "${source_url}" "${git_branch}")" || return 1
    elif [[ -n ${git_tag} ]]; then
        calc_commit="$(git ls-remote -- "${source_url}" "${git_tag}")" || return 1
    elif [[ -n ${git_commit} ]]; then
        calc_commit="${git_commit}"
    else
        calc_commit="$(git ls-remote -- "${source_url}" HEAD)" || return 1
    fi
    comp_git_pkgver="${calc_commit:0:8}"
}

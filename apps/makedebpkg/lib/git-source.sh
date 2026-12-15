#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Git recipe fields come from the validated debscript.
# shellcheck disable=SC2154
prepare_git_source() {
    local -a branch_option=()
    if [[ ${debscript_tag:-} ]]; then branch_option=(--branch "$debscript_tag"); fi
    if [[ ${debscript_branch:-} ]]; then branch_option=(--branch "$debscript_branch"); fi
    runuser -u nobody -- env HOME="$PWD" git clone --depth 1 --single-branch \
        "${branch_option[@]}" -- "$debscript_source" source
    git_commit="$(runuser -u nobody -- git -C source rev-parse HEAD)"
    git_timestamp="$(runuser -u nobody -- git -C source show -s --format=%ct HEAD)"
    git_version="0~git$(date -u -d "@$git_timestamp" +%Y%m%d%H%M%S).${git_commit:0:12}"
    if [[ ${debscript_tag:-} =~ ^v?([0-9][0-9A-Za-z.+~]*)$ ]]; then
        git_version="${BASH_REMATCH[1]}-debstall1"
    fi
    dpkg --validate-version "$git_version"
    export SOURCE_DATE_EPOCH="$git_timestamp"
    # Source provenance is consumed by the Debian backend.
    # shellcheck disable=SC2034
    debian_source="$debscript_source@$git_commit"
    rm -rf -- source/debian source/.git
}

#!/bin/bash

#  ____  _____ ____ ____ _____  _    _     _
# |  _ \| ____| __ ) ___|_   _|/ \  | |   | |
# | | | |  _| |  _ \___ \ | | / _ \ | |   | |
# | |_| | |___| |_) |__) || |/ ___ \| |___| |___
# |____/|_____|____/____/ |_/_/   \_\_____|_____|
#
# Copyright (C) 2020-present
#
# This file is part of Debstall, based on Pacstall.
#
# Debstall is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, version 3 of the License
#
# Debstall is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with Debstall. If not, see <https://www.gnu.org/licenses/>.

{ ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }

function dep_const.apt_status() {
    local status
    if [[ -z $1 ]]; then
        printf '%s\n' missing
    elif status="$(/usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" dependency-status "$1")"; then
        printf '%s\n' "$status"
    else
        printf '%s\n' error
    fi
}

# https://stackoverflow.com/a/17841619/13449010
function dep_const.join_by() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local d="${1-}" f="${2-}"
    if shift 2; then
        printf "%s" "${f}" "${@/#/$d}"
    fi
}

# @description Splits a pipe delimited string into newlines
# @internal
#
# @example
#   dep_const.pipe_split "foo | bar | baz" out_array
#
# @arg $1 string A pipe delimited string.
# @arg $2 string An array name to save split into.
function dep_const.pipe_split() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local pipe_str="${1}"
    local -n out_var_pipe="${2}"
    # shellcheck disable=SC2034
    mapfile -t out_var_pipe <<< "${pipe_str// \| /$'\n'}"
}

# @description Formats a bash array into a control file array style
# @internal
#
# @example
#   dep_const.comma_array input_arr output_str
#
# @arg $1 string A bash array.
# @arg $2 string An output string.
function dep_const.comma_array() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local -n input_arr="${1}"
    local -n output_str="${2}"
    printf -v output_str '%s, ' "${input_arr[@]}"
    printf -v output_str '%s' "${output_str%, }"
}

# @description Splits a versioned package into its name and version
# @internal
#
# @example
#   dep_const.split_name_and_version "pkg>=1.0.0" out_array
#
# @arg $1 string A versioned package.
# @arg $2 string An array name to save name and version into.
function dep_const.split_name_and_version() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local string="${1}"
    local -n out_var="${2}"
    # shellcheck disable=SC2034
    case "${string}" in
        *"<="*) out_var=("${string%%<=*}" "${string##*<=}") ;;
        *">="*) out_var=("${string%%>=*}" "${string##*>=}") ;;
        *"="*) out_var=("${string%%=*}" "${string##*=}") ;;
        *"<"*) out_var=("${string%%<*}" "${string##*<}") ;;
        *">"*) out_var=("${string%%>*}" "${string##*>}") ;;
        *) out_var=("${string}") ;;
    esac
}

# Prefer a satisfied installed dependency, then the first available alternative.
function dep_const.get_pipe() {
    local -a alternatives=()
    dep_const.pipe_split "$1" alternatives
    /usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" choose-dependency "${alternatives[@]}"
}

# @description Removes description from string
# @internal
#
# @example
#   dep_const.strip_description "foo: description for foo" boo
#
# @arg $1 string A string description.
# @arg $2 string A variable to output the package to.
function dep_const.strip_description() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local -n desc_out="${2}"
    # shellcheck disable=SC2034
    printf -v desc_out "%s" "${1%%: *}"
}

# @description Extracts description from string
# @internal
#
# @example
#   dep_const.extract_description "foo: description for foo" doo
#
# @arg $1 string A string description.
# @arg $2 string A variable to output the description to.
function dep_const.extract_description() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local -n desc_ext="${2}"
    # shellcheck disable=SC2034
    printf -v desc_ext "%s" "${1##*: }"
}

# @description Formats a string into a control file compatible version string
# @internal
#
# @example
#   dep_const.format_version "pkg>=1.2.3"
#   dep_const.format_version "pkg<=0.0.1"
#
# @arg $1 string A versioned string.
# @arg $2 string An array name to append to.
function dep_const.format_version() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local str="${1}" const relation pkg_stuff=() constraints=('<=' '>=' '=' '<' '>')
    local -n out_arr="${2}"
    for const in "${constraints[@]}"; do
        if [[ $str == *"${const}"* ]]; then
            if [[ ${const} =~ ^(<|>)$ ]]; then
                # Debian wants << and >> in the control file instead of < and >, idk why but yeah
                relation="${const}${const}"
            else
                relation="${const}"
            fi
            dep_const.split_name_and_version "${str}" pkg_stuff
            if [[ ${str} =~ \(.+\) ]]; then
                out_arr+=("${pkg_stuff[0]} ${relation} ${pkg_stuff[1]}")
            else
                out_arr+=("${pkg_stuff[0]} (${relation} ${pkg_stuff[1]})")
            fi
            break
        # Are we at the last element in constraints[@]? If so, that means we have a normal string
        elif [[ ${const} == "${constraints[-1]}" ]]; then
            out_arr+=("${str}")
        fi
    done
}

function dep_const.is_pipe() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    if perl -ne 'exit 1 unless /^(?:[^\s|:]+(?::[^\s|:]+)?\s\|\s)+[^\s|:]+(?::[^\s|:]+)?(?::\s[^|:]+)?(?<!\s)$/' <<< "$1"; then
        return 0
    else
        { ignore_stack=true; return 1; }
    fi
}

# @description Formats an array into a control file compatible list
# @internal
#
# @example
#   foo=("opt:amd64>=1.2.3 | bruh:arm64<1.2.0: optdepends string" "blorg>=1.2.3 | larp<=0.0.1")
#   dep_const.format_control foo out
#   declare -p out
#   declare -a out=([0]="opt:amd64 (>= 1.2.3) | bruh:arm64 (<< 1.2.0)" [1]="blorg (>= 1.2.3) | larp (<= 0.0.1)")
#
# @arg $1 string An array name.
# @arg $2 string An array name to output to.
function dep_const.format_control() {
    # shellcheck disable=SC2034
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local i z strip pipes=() formatted_pipes=() dep_arr=()
    local -n deps="${1}"
    local -n out="${2}"
    for i in "${deps[@]}"; do
        unset formatted_pipes
        # We can strip out the description because the only people that need it are maintainers.
        dep_const.strip_description "${i}" strip
        # Regex to check for spaced pipe delimited strings ('this | that') and that the last char is not a pipe.
        if dep_const.is_pipe "${strip}"; then
            dep_const.pipe_split "${strip}" pipes
            for z in "${pipes[@]}"; do
                dep_const.format_version "${z}" formatted_pipes
            done
            dep_arr+=("$(dep_const.join_by ' | ' "${formatted_pipes[@]}")")
        else
            dep_const.format_version "${strip}" dep_arr
        fi
    done
    # shellcheck disable=SC2034
    out=("${dep_arr[@]}")
}

function recipe_debian_version() {
    local package="$1" upstream="$2" release="$3" epoch="$4" revision="${5:-}"
    local suffix=pacstall
    [[ $package != *-repo ]] || suffix=debstall
    printf '%s%s-%s%s%s\n' "${epoch:+$epoch:}" "$upstream" "$suffix" "${release:-1}" "${revision:+~git$revision}"
}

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

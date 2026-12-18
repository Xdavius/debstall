#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function cleanup() {
    [[ ! ${PACDIR:-} ]] || rm -f -- "$PACDIR/${PACKAGE:-}.pacscript"
    return 0
}

function check_url() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    if [[ ${1} == "file://"* ]]; then
        if ! [[ -f ${1/"file://"/} ]]; then
            { ignore_stack=true; return 1; }
        fi
    else
        local http_code="$(curl --location -o /dev/null -s --head --write-out '%{http_code}\n' -- "${1}")"
        case "${http_code}" in
            000)
                if [[ ${1} == *"packagelist" ]]; then
                    fancy_message error $"Packagelist not found"
                    suggested_solution $"Confirm that '%b' exists" "${UGreen}$1${NC}"
                else
                    fancy_message error $"Failed to download file, check your connection"
                fi
                error_log 1 "get ${PACKAGE} pacscript"
                { ignore_stack=true; return 1; }
                ;;
            404)
                fancy_message error $"The URL cannot be found"
                suggested_solution $"Confirm that '%b' exists" "${UGreen}$1${NC}"
                { ignore_stack=true; return 1; }
                ;;
            200 | 301 | 302)
                return 0
                ;;
            *)
                fancy_message error $"Failed with http code %s" "${http_code}"
                suggested_solution $"Confirm that '%b' is accessible" "${UGreen}$1${NC}"
                { ignore_stack=true; return 1; }
                ;;
        esac
    fi
}

function has_command() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    if [[ -x $(command -v "$1" 2> /dev/null) ]]; then
        return 0
    else
        { ignore_stack=true; return 1; }
    fi
}

function download() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local src="$1" out="${2:-${src##*/}}"
    if [[ $DEBSTALL_DOWNLOADER != "payload" ]]; then
        sudo rm -f "${out:?}"
    fi
    if [[ -z $DEBSTALL_DOWNLOADER || -f "${PACDIR}-pacdeps-$PACKAGE" ]]; then
        if has_command axel; then
            DEBSTALL_DOWNLOADER=axel
        elif has_command wget; then
            DEBSTALL_DOWNLOADER=wget
        else
            DEBSTALL_DOWNLOADER=curl
        fi
    fi
    ${DEBSTALL_VERBOSE} && [[ ${DEBSTALL_DOWNLOADER} != "verbose-"* ]] && DEBSTALL_DOWNLOADER="verbose-${DEBSTALL_DOWNLOADER}"

    case "$DEBSTALL_DOWNLOADER" in
        verbose-axel)
            axel -ao "$out" "$src" || { ignore_stack=true; return 1; }
            ;;
        axel)
            axel -a -q -o "$out" "$src" || { ignore_stack=true; return 1; }
            ;;
        verbose-curl)
            curl -L -# -o "$out" "$src" || { ignore_stack=true; return 1; }
            ;;
        curl)
            curl -sSL -o "$out" "$src" || { ignore_stack=true; return 1; }
            ;;
        verbose-wget)
            wget -q --show-progress --progress=bar:force -O "$out" -- "$src" 2>&1 || { ignore_stack=true; return 1; }
            ;;
        payload) ;;
        wget | *)
            wget -q -O "$out" -- "$src" 2>&1 || { ignore_stack=true; return 1; }
            ;;
    esac
}

function is_apt_package_installed() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local precheck="${1}" status pkg_split
    # break out into ([0]=name [1]=compare [2]=version) if constraints present
    case "${precheck}" in
        *"<="*) pkg_split=("${precheck%%<=*}" "le" "${precheck##*<=}") ;;
        *">="*) pkg_split=("${precheck%%>=*}" "ge" "${precheck##*>=}") ;;
        *"="*) pkg_split=("${precheck%%=*}" "eq" "${precheck##*=}") ;;
        *"<"*) pkg_split=("${precheck%%<*}" "lt" "${precheck##*<}") ;;
        *">"*) pkg_split=("${precheck%%>*}" "gt" "${precheck##*>}") ;;
        *) pkg_split=("${precheck}") ;;
    esac
    # record ([0]=installed [1]=version) if present
    mapfile -t status < <(dpkg-query -W --showformat='${db:Status-Status}\n${Version}' "${pkg_split[0]}" 2> /dev/null)
    if [[ ${status[0]} == "installed" ]]; then
        if [[ -n "${pkg_split[1]}" ]]; then
            if ! dpkg --compare-versions "${status[1]}" "${pkg_split[1]}" "${pkg_split[2]}"; then
                { ignore_stack=true; return 1; }
            fi
        fi
        return 0
    else
        { ignore_stack=true; return 1; }
    fi
}

function array.contains() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local check
    local -n arra="${1:?No array passed to array.contains}"
    local input="${2:?No input given to array.contains}"
    for check in "${arra[@]}"; do
        if [[ ${check} == "${input}" ]]; then
            return 0
        fi
    done
    { ignore_stack=true; return 1; }
}

function getMasks() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local pkgs pkg package_group_snapshot
    local -n masks="${1}"
    package_group_snapshot="$(package_group_members)" || return 1
    mapfile -t pkgs < <(cut -f2 <<< "$package_group_snapshot" | LC_ALL=C sort -u)
    if ((${#pkgs[@]} == 0)); then
        return 0
    fi
    for pkg in "${pkgs[@]}"; do
        package_group_load "$pkg" || continue
        if [[ -n ${_mask[*]} ]]; then
            masks+=("${_mask[@]}")
        fi
        unset _pacstall_depends _pacdeps _name _version _install_date _date _homepage _gives _remoterepo _remotebranch _mask _upgrade 2> /dev/null
    done
}

function getMasks_offending_pkg() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local the_name="${1}" pkgs pkg package_group_snapshot
    package_group_snapshot="$(package_group_members)" || return 1
    mapfile -t pkgs < <(cut -f2 <<< "$package_group_snapshot" | LC_ALL=C sort -u)
    if ((${#pkgs[@]} == 0)); then
        return 0
    fi
    for pkg in "${pkgs[@]}"; do
        package_group_load "$pkg" || continue
        if [[ -n ${_mask[*]} ]]; then
            if array.contains _mask "${the_name}"; then
                echo "${pkg}"
                return 0
            fi
        fi
        unset _pacstall_depends _pacdeps _name _version _install_date _date _homepage _gives _remoterepo _remotebranch _mask _upgrade 2> /dev/null
    done
    { ignore_stack=true; return 1; }
}

function apt_update() {
    # run sudo apt update if it's been more than a week
    eval "$(apt-config shell State Dir::State)"
    eval "$(apt-config shell List Dir::State::Lists)"
    [[ -z "$(find -H "/${State}/${List}" -maxdepth 0 -mtime -7)" ]] && sudo apt-get update -qq --allow-releaseinfo-change
    unset State List
}

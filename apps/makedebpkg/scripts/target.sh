#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function calc_distro() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local distro_pretty_name key value
    while IFS='=' read -r key value; do
        case "${key}" in
            "ID") distro_name="${value//\"/}" ;;
            "VERSION_CODENAME") distro_version_name="${value//\"/}" ;;
            "VERSION_ID") distro_version_number="${value//\"/}" ;;
            "DEBIAN_CODENAME") distro_parent="debian" distro_parent_vname="${value//\"/}" ;;
            "UBUNTU_CODENAME") distro_parent="ubuntu" distro_parent_vname="${value//\"/}" ;;
            "PRETTY_NAME") distro_pretty_name="${value//\"/}" ;;
        esac
    done < /etc/os-release
    if [[ "${distro_name}" == "debian" ]]; then
        distro_version_number="$(awk -F',' -v ver="${distro_version_name}" '$3 == ver {print $1}' "/usr/share/distro-info/debian.csv")"
    elif [[ "${distro_name}" == "devuan" ]]; then
        distro_parent="debian"
        if [[ ${distro_version_name##* } == "ceres" ]]; then
            distro_version_name="${distro_version_name%% *}"
            distro_parent_vname="sid"
        else
            read -r distro_parent_vname < /etc/debian_version
            if [[ "${distro_parent_vname}" =~ '.' ]]; then
                distro_parent_vname="$(awk -F',' -v ver="${distro_parent_vname%%.*}" '$1 == ver {print $3}' "/usr/share/distro-info/debian.csv")"
            fi
        fi
    fi
    if [[ ${distro_pretty_name##*/} == "sid" || ${distro_version_name} == "kali-rolling" ]]; then
        distro_parent="debian"
        distro_parent_vname="sid"
    fi
    if [[ -n "${distro_parent}" ]]; then
        if [[ ${distro_name} == "ubuntu" && ${distro_version_name} == "${distro_parent_vname}" ]]; then
            # have to set this empty instead of unsetting as the local is higher up
            distro_parent_vname=""
        else
            distro_parent_number="$(awk -F',' -v ver="${distro_parent_vname}" '$3 == ver { gsub(" LTS", "", $1); print $1 }' "/usr/share/distro-info/${distro_parent}.csv")"
            if [[ ${distro_parent_vname} == "sid" ]]; then
                distro_parent_number="sid"
            elif [[ ${distro_parent_vname} == "devel" ]]; then
                distro_parent_number="devel"
            fi
        fi
    fi
}

function set_distro() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local distro_name distro_version_name distro_version_number distro_parent distro_parent_vname distro_parent_number
    calc_distro

    if [[ ${1} == "parent" ]]; then
        if [[ ${2} == "number" ]]; then
            echo "${distro_parent_number:-${distro_version_number}}"
        else
            echo "${distro_parent:-${distro_name}}:${distro_parent_vname:-${distro_version_name}}"
        fi
    elif [[ ${1} == "number" ]]; then
        echo "${distro_version_number}"
    else
        echo "${distro_name}:${distro_version_name}"
    fi
}

function get_compatible_releases() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    # example for this function is "ubuntu:jammy"
    local distro_name distro_version_name distro_version_number distro_parent distro_parent_vname distro_parent_number is_compat=false comp_list=("${@,,}")
    calc_distro
    for key in "${comp_list[@]}"; do
        # check for `*:jammy`
        if [[ $key == "*:"* ]]; then
            # check for `22.04` or `jammy`
            if [[ ${key#*:} == "${distro_version_number}" ||
                ${key#*:} == "${distro_version_name}" ||
                ${key#*:} == "${distro_parent_number}" ||
                ${key#*:} == "${distro_parent_vname}" ]]; then
                is_compat=true
                break
            fi
        # check for `ubuntu:*`
        elif [[ $key == *":*" ]]; then
            # check for `ubuntu`
            if [[ ${key%%:*} == "${distro_name}" || ${key%%:*} == "${distro_parent}" ]]; then
                is_compat=true
                break
            fi
        elif [[ ${key} == "${distro_name}:${distro_version_name}" ||
            ${key} == "${distro_name}:${distro_version_number}" ||
            ${key} == "${distro_parent}:${distro_parent_vname}" ||
            ${key} == "${distro_parent}:${distro_parent_number}" ]]; then
            # check for `ubuntu:jammy` or `ubuntu:22.04`
            is_compat=true
            break
        fi
    done
    if [[ ${is_compat} == "false" || ${is_compat} != "true" ]]; then
        fancy_message error $"This Pacscript does not work on %b" "${BBlue}${distro_name}:${distro_version_name}${NC}/${BBlue}${distro_name}:${distro_version_number}${NC}"
        { ignore_stack=true; return 1; }
    fi
    return 0
}

function get_incompatible_releases() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    # example for this function is "ubuntu:jammy"
    local distro_name distro_version_name distro_version_number distro_parent distro_parent_vname distro_parent_number incomp_list=("${@}") incomp_keys=() key reason
    calc_distro

    for key in "${incomp_list[@]}"; do
        key="${key,,}"
        incomp_keys+=("${key%%\[*}")
    done

    if ! array.contains incomp_keys "${distro_name}:${distro_version_name}" && \
        ! array.contains incomp_keys "${distro_name}:${distro_version_number}" && \
        ! array.contains incomp_keys "${distro_name}:*" && \
        ! array.contains incomp_keys "*:${distro_version_name}" && \
        ! array.contains incomp_keys "*:${distro_version_number}"; then
        if [[ -n ${distro_parent_vname} ]] && \
            { array.contains incomp_keys "${distro_parent}:${distro_parent_vname}" || \
            array.contains incomp_keys "${distro_parent}:${distro_parent_number}" || \
            array.contains incomp_keys "${distro_parent}:*" || \
            array.contains incomp_keys "*:${distro_parent_vname}" || \
            array.contains incomp_keys "*:${distro_parent_number}";
        }; then
            distro_name="${distro_parent}"
            distro_version_name="${distro_parent_vname}"
            if [[ -n ${distro_parent_number} ]]; then
                distro_version_number="${distro_parent_number}"
            fi
        fi
    fi
    for incompat in "${incomp_list[@]}"; do
        key="${incompat,,}"
        key="${key%%\[*}"
        if [[ ${incompat} =~ "[" ]]; then
            reason="${incompat#*\[}"
            if [[ ${reason} != "${incompat}" ]]; then
                reason="${reason%\]}"
            fi
        fi

        # check for `*:jammy`
        if [[ $key == "*:"* ]]; then
            # check for `22.04` or `jammy`
            if [[ ${key#*:} == "${distro_version_number}" || ${key#*:} == "${distro_version_name}" ]]; then
                if [[ -n ${reason} ]]; then
                    fancy_message error $"This Pacscript does not work on %b: %b" "${BBlue}${distro_version_name}${NC}/${BBlue}${distro_version_number}${NC}" "${reason}"
                else
                    fancy_message error $"This Pacscript does not work on %b" "${BBlue}${distro_version_name}${NC}/${BBlue}${distro_version_number}${NC}"
                fi
                { ignore_stack=true; return 1; }
            fi
        # check for `ubuntu:*`
        elif [[ $key == *":*" ]]; then
            # check for `ubuntu`
            if [[ ${key%%:*} == "${distro_name}" ]]; then
                if [[ -n ${reason} ]]; then
                    fancy_message error $"This Pacscript does not work on %b: %b" "${BBlue}${distro_name}${NC}" "${reason}"
                else
                    fancy_message error $"This Pacscript does not work on %b" "${BBlue}${distro_name}${NC}"
                fi
                { ignore_stack=true; return 1; }
            fi
        else
            # check for `ubuntu:jammy` or `ubuntu:22.04`
            if [[ $key == "${distro_name}:${distro_version_name}" || $key == "${distro_name}:${distro_version_number}" ]]; then
                if [[ -n ${reason} ]]; then
                    fancy_message error $"This Pacscript does not work on %b: %b" "${BBlue}${distro_name}:${distro_version_name}${NC}/${BBlue}${distro_name}:${distro_version_number}${NC}" "${reason}"
                else
                    fancy_message error $"This Pacscript does not work on %b" "${BBlue}${distro_name}:${distro_version_name}${NC}/${BBlue}${distro_name}:${distro_version_number}${NC}"
                fi
                { ignore_stack=true; return 1; }
            fi
        fi
    unset key reason
    done
}

function is_compatible_arch() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local inarch=("${@}") ret=1 pacarch farch
    # shellcheck disable=SC2076,SC2153
    if array.contains inarch "any" \
        || array.contains inarch "all" \
        || array.contains inarch "${CARCH}" \
        || array.contains inarch "${AARCH}"; then
        ret=0
    elif [[ -n ${FARCH[*]} ]]; then
        for pacarch in "${inarch[@]}"; do
            for farch in "${FARCH[@]}"; do
                if [[ ${pacarch} == "${farch}" ]]; then
                    fancy_message warn $"This package is for %b, which is a foreign architecture" "${BBlue}${farch}${NC}"
                    # ideally we want to `export CARCH="${farch}"`, but this won't fundamentally work until we utilize .SRCINFO properly
                    ret=0
                    break
                fi
            done
            if ((ret == 0)); then
                break
            fi
        done
    fi
    if ((ret == 1)); then
        fancy_message error $"This Pacscript does not work on %b" "${BBlue}${CARCH}/${AARCH}${NC}"
    fi
    { ignore_stack=true; return "${ret}"; }
}

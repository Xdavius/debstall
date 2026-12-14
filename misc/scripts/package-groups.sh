#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function package_group_members() {
    python3 -IB "$SCRIPTDIR/libdebstall/inventory_adapter.py" members "$METADIR"
}

function package_group_flat() {
    python3 -IB "$SCRIPTDIR/libdebstall/inventory_adapter.py" flat "$METADIR"
}

function package_group_list() {
    python3 -IB "$SCRIPTDIR/libdebstall/inventory_adapter.py" groups "$METADIR"
}

function package_group_distro_versions() {
    python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" distribution-versions "$@"
}

function package_group_remove() {
    local requested="$1" restore="$2" dry_run="$3"
    local id spec is_group=0 resolved selection status interaction
    local -a packages=() targets=() command=() simulation=()
    local -A seen=() entries=()
    if [[ $requested != apt:* ]] &&
        selection="$(python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" remove-selection "$METADIR" "${requested#recipe:}")"; then
        is_group="${selection%%$'\n'*}"
    else
        status=$?
        if [[ $requested == apt:* || $status == 2 && $requested != recipe:* ]] && ((!restore)); then
            local intent=apply
            ((dry_run == 0)) || intent=preview
            apt_package_transaction "$intent" remove "${requested#apt:}"
            return $?
        fi
        if [[ $requested == apt:* || $status == 2 ]]; then
            fancy_message error $"%s is not installed" "$requested"
        fi
        return 1
    fi
    requested="${requested#recipe:}"
    while IFS=$'\t' read -r id spec; do
        entries["$id"]=1
        [[ ! ${seen[$spec]:-} ]] || continue
        seen["$spec"]=1
        packages+=("$spec")
    done <<< "${selection#*$'\n'}"

    if ((is_group && !restore && !dry_run)) && [[ ( -t 0 || ${DEBSTALL_DECISION_FD:-} ) && ${DISABLE_PROMPTS:-no} != yes ]]; then
        if resolved="$(package_group_distro_versions "${packages[@]}")"; then
            ask $"Restore the distribution versions of %s instead of removing the packages?" "$requested" Y
            restore="${answer:-0}"
        fi
    fi
    if ((restore)); then
        if [[ -z ${resolved:-} ]]; then
            resolved="$(package_group_distro_versions "${packages[@]}")" || return 1
        fi
        mapfile -t targets <<< "$resolved"
        command=(--allow-downgrades --no-remove install "${targets[@]}")
    else
        command=(remove "${packages[@]}")
    fi
    simulation=(normal)
    if ((restore)); then
        simulation=(strict)
    elif ((is_group)); then
        simulation=(strict "${packages[@]}")
    fi
    if ((dry_run)); then
        python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" simulate "${simulation[@]}" -- "${command[@]}"
        return $?
    fi
    interaction=interactive
    [[ ${DISABLE_PROMPTS:-no} != yes ]] || interaction=automatic
    # Keep records and any legacy pins until dpkg has replaced or removed the old package.
    python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" apply "$interaction" "${simulation[@]}" -- "${command[@]}" || return 1
    local -a privilege=()
    ((EUID == 0)) || privilege=(sudo)
    "${privilege[@]}" /usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" remove-records \
        "$METADIR" /etc/apt/preferences.d "${!entries[@]}" -- "${targets[@]}"
}

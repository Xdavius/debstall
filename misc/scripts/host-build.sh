#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

# A caller can supply associative decision maps and run the worker without a
# terminal. The Bash CLI can also supply interactive adapters.
function host_recipe_confirm() {
    local decision="$1" fallback="$2"
    shift 2
    if [[ ${DEBSTALL_DECISION_FD:-} && $decision == edit:* ]]; then
        answer=0
        return 0
    fi
    local supplied=''
    if [[ $(declare -p DEBSTALL_HOST_ANSWERS 2>/dev/null) == 'declare -A '* ]]; then
        supplied="${DEBSTALL_HOST_ANSWERS[$decision]:-}"
    fi
    if [[ -z $supplied && ${DISABLE_PROMPTS:-no} != yes ]] &&
        declare -F host_recipe_confirm_ui >/dev/null; then
        host_recipe_confirm_ui "$fallback" "$@"
        return
    fi
    case "${supplied:-$fallback}" in
        Y|y|yes) answer=1 ;;
        N|n|no) answer=0 ;;
        *) printf 'Invalid decision for %s.\n' "$decision" >&2; return 1 ;;
    esac
}

function host_recipe_pick() {
    local kind="$1" group="$2" item selection supplied=''
    local -n options="$3" chosen="$4"
    local -a indices=()
    chosen=()
    if [[ $(declare -p DEBSTALL_HOST_SELECTIONS 2>/dev/null) == 'declare -A '* ]]; then
        supplied="${DEBSTALL_HOST_SELECTIONS[$kind:$group]:-}"
    fi
    if [[ -n $supplied ]]; then
        read -ra indices <<< "$supplied"
    elif [[ ${DISABLE_PROMPTS:-no} != yes ]] && declare -F host_recipe_pick_ui >/dev/null; then
        host_recipe_pick_ui "$kind" "$3" indices || return 1
    else
        chosen=("${options[@]}")
        return 0
    fi
    for selection in "${indices[@]}"; do
        [[ $selection != 0 && $selection != n ]] || continue
        if [[ ! $selection =~ ^[1-9][0-9]{0,5}$ ]] || ((selection > ${#options[@]})); then
            printf 'Invalid selection for %s: %s\n' "$kind" "$selection" >&2
            return 1
        fi
        item="${options[selection-1]}"
        if ! array.contains chosen "$item"; then chosen+=("$item"); fi
    done
}

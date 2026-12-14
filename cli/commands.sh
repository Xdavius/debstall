#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function engine_command() {
    local -a options=("${terminal_options[@]}")
    [[ $DISABLE_PROMPTS != yes ]] || options+=(automatic)
    ((DEBSTALL_INSTALL)) || options+=(build_only)
    ((DEBSTALL_DEBUG == 0)) || options+=(debug)
    [[ ! $KEEP ]] || options+=(keep)
    [[ ! $NOCHECK ]] || options+=(no_check)
    [[ ! $NOSANDBOX ]] || options+=(no_sandbox)
    [[ $DEBSTALL_VERBOSE != false ]] || options+=(quiet)
    export DEBSTALL_TERMINAL_OPTIONS="${options[*]}"
    export DEBSTALL_SUPPRESS_SOLUTIONS="${DEBSTALL_SUPPRESS_SOLUTIONS:-false}"
    exec /usr/bin/python3 -IB "$SCRIPTDIR/cli/protocol-client.py" /usr/bin/debstall-engine "$@"
}

terminal_options=()
export DEBSTALL_TERMINAL_ROOT=0
case "$1" in
    -I|--install)
        if [[ $2 == pac ]]; then
            echo -e "$pac_text\n$pac_body\n~ Rick Pacsley ~"
            exit 0
        fi
        DEBSTALL_TERMINAL_ROOT=1
        engine_command packages.install "${@:2}"
        ;;
    -Up|--upgrade)
        (($# == 1)) || { fancy_message error $"Invalid argument '%s'" "${*:2}"; exit 1; }
        DEBSTALL_TERMINAL_ROOT=1
        engine_command recipes.upgrade
        ;;
    -Lu|--list-upgrades)
        (($# == 1)) || { fancy_message error $"Invalid argument '%s'" "${*:2}"; exit 1; }
        engine_command upgrades.list
        ;;
    --repo-packages)
        if [[ ! $2 ]] || ((!DEBSTALL_INSTALL)); then
            printf 'Usage: debstall --repo-packages <recipe-repo> [package ...]\n' >&2
            exit 1
        fi
        DEBSTALL_TERMINAL_ROOT=1
        engine_command repository.install "${@:2}"
        ;;
    -R|--remove)
        targets=()
        for arg in "${@:2}"; do
            case "$arg" in
                --restore) terminal_options+=(restore) ;;
                --dry-run) terminal_options+=(dry_run) ;;
                -*) fancy_message error $"Invalid argument '%s'" "$arg"; exit 1 ;;
                *) targets+=("$arg") ;;
            esac
        done
        if ((!${#targets[@]})); then
            fancy_message error $"You failed to specify a package"
            exit 1
        fi
        if [[ " ${terminal_options[*]} " == *' restore '* ]] && (("${#targets[@]}" != 1)); then
            fancy_message error $"Restore one recipe at a time"
            exit 1
        fi
        if [[ " ${terminal_options[*]} " != *' dry_run '* ]]; then DEBSTALL_TERMINAL_ROOT=1; fi
        engine_command packages.remove "${targets[@]}"
        ;;
    -S|--search) engine_command packages.search "${@:2}" ;;
    -Sd|--search-description)
        terminal_options+=(by_description)
        engine_command packages.search "${@:2}"
        ;;
    -Si|--search-info) engine_command packages.details "${@:2}" ;;
    -D|--download) engine_command packages.download "${@:2}" ;;
    -A|--add-repo)
        DEBSTALL_TERMINAL_ROOT=1
        engine_command catalog.add "${@:2}"
        ;;
    -Rr|--remove-repo)
        DEBSTALL_TERMINAL_ROOT=1
        engine_command catalog.remove "${@:2}"
        ;;
    -M|--mark)
        DEBSTALL_TERMINAL_ROOT=1
        engine_command packages.mark "${@:2}"
        ;;
    -Qa|--quality-assurance)
        [[ ${GITHUB_ACTIONS:-} != true ]] || export DISABLE_PROMPTS=yes
        DEBSTALL_TERMINAL_ROOT=1
        engine_command recipes.qa "${@:2}"
        ;;
    -Ci|--cache-info|-T|--tree)
        if [[ ! $2 ]]; then
            fancy_message error $"You failed to specify a package"
            exit 1
        fi
        if [[ $1 == -T || $1 == --tree ]]; then
            engine_command packages.files "${@:2}"
        fi
        engine_command packages.info "${@:2}"
        ;;
    -L|--list)
        if [[ $# == 2 && $2 == --groups ]] || [[ $# == 1 && -t 1 ]]; then
            engine_command groups.list
        elif (($# == 1)); then
            engine_command groups.names
        else
            fancy_message error $"Invalid argument '%s'" "${*:2}"
            exit 1
        fi
        ;;
    *)
        fancy_message error $"Invalid argument '%s'" "$1"
        exit 3
        ;;
esac

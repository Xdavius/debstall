#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

if [[ ! ${DEBSTALL_DECISION_FD:-} =~ ^[0-9]+$ || $# -lt 3 ]]; then
    printf '%s\n' 'The host worker requires an engine session.' >&2
    exit 1
fi

export SCRIPTDIR="$1" METADIR="$2"
operation="$3"
shift 3

export PACTMP="${DEBSTALL_TMPDIR:-/tmp}"
workspace="$(mktemp -d -- "$PACTMP/debstall-session.XXXXXXXX")" || exit 1
trap 'if [[ ${KEEP:-} && -d ${PACDIR}-keep ]]; then
          printf "Build files kept in %s\n" "${PACDIR}-keep"
      else
          rm -rf -- "$workspace"
      fi' EXIT
chmod 755 "$workspace" || exit 1
export PACDIR="$workspace/work" STAGEDIR="$workspace/stage"
mkdir -- "$PACDIR" "$STAGEDIR" || exit 1
export LOGDIR=/var/log/debstall/error_log
printf -v LOGFILE '%s/%(%F_%T)T.log' "$LOGDIR" -1
export LOGFILE
export DEBSTALL_USER="${SUDO_USER:-$(id -un)}" DEBSTALL_DEBUG=0 DEBSTALL_VERBOSE=true DEBSTALL_INSTALL=1
[[ $DEBSTALL_USER =~ ^[a-zA-Z0-9_.-]+[$]?$ ]] && id -- "$DEBSTALL_USER" >/dev/null || exit 1
export DISABLE_PROMPTS=no DEBIAN_FRONTEND=noninteractive NO_COLOR=1
export DEBSTALL_SUPPRESS_SOLUTIONS="${DEBSTALL_SUPPRESS_SOLUTIONS:-true}"
export TEXTDOMAIN=debstall TEXTDOMAINDIR=/usr/share/locale
unset DEBSTALL_IN_CLEAN_BUILD NOSANDBOX LIST_ONLY KEEP NOCHECK DEBSTALL_CATALOG_FILE
restore=0 dry_run=0 search_mode=name
read -ra workflow_options <<< "${DEBSTALL_WORKFLOW_OPTIONS:-}"
for option in "${workflow_options[@]}"; do
    case "$option" in
        automatic) DISABLE_PROMPTS=yes ;;
        build_only) DEBSTALL_INSTALL=0; export PACDEB_DIR="$PWD" ;;
        keep) KEEP=true ;;
        no_check) NOCHECK=true ;;
        quiet) DEBSTALL_VERBOSE=false ;;
        no_sandbox) NOSANDBOX=true ;;
        debug) DEBSTALL_DEBUG=1 ;;
        restore) restore=1 ;;
        dry_run) dry_run=1 ;;
        by_description) search_mode=description ;;
    esac
done
((DEBSTALL_DEBUG == 0)) || set -x

source "$SCRIPTDIR/scripts/report.sh" || exit 1
source "$SCRIPTDIR/scripts/runtime.sh" || exit 1
def_colors
decl_scriptvars
{ export ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
source "$SCRIPTDIR/scripts/error-log.sh" || exit 1
source "$SCRIPTDIR/scripts/bwrap.sh" || exit 1
source "$SCRIPTDIR/scripts/install-recipes.sh" || exit 1
export type=install

function recipe_decision() {
    /usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/recipe_decisions.py" "$@"
}
export -f recipe_decision

function ask() {
    local template="$1" prompt reply=no
    shift
    local fallback="${@: -1}"
    if [[ $fallback == Y || $fallback == N ]]; then
        printf -v prompt "$template" "${@:1:$#-1}"
    else
        printf -v prompt "$template" "$@"
        fallback=N
    fi
    if [[ ${DEBSTALL_DECISION_FD:-} && $DISABLE_PROMPTS != yes ]]; then
        reply="$(recipe_decision confirm "$prompt" "$fallback")" || exit 1
    elif [[ $fallback == Y ]]; then
        reply=yes
    fi
    answer=0
    [[ $reply != yes ]] || answer=1
    export answer
}

function select_options() {
    local prompt="$1" count="$2" kind="$3" index reply
    local -a labels=()
    for ((index = 1; index <= count; index++)); do labels+=("$index"); done
    if [[ $kind == architectures && $count == 1 ]]; then labels=("$optional_arches"); fi
    if [[ ${DEBSTALL_DECISION_FD:-} && $DISABLE_PROMPTS != yes ]]; then
        reply="$(recipe_decision select "$prompt" all "${labels[@]}")" || exit 1
    else
        reply="$(seq -s ' ' 1 "$count")" || return 1
    fi
    printf '%s\n' "${reply:-n}" > "${PACDIR}-selectopts-$kind-${pkgbase:-$pacname}"
}

function host_recipe_confirm_ui() {
    local fallback="$1"
    shift
    ask "$@" "$fallback"
}

function host_recipe_pick_ui() {
    local kind="$1" reply prompt
    local -n menu_options="$2" menu_indices="$3"
    if [[ $kind == pkgbase ]]; then
        prompt=$"Select packages to be built"
    else
        prompt=$"Select optional dependencies to install"
    fi
    reply="$(recipe_decision select "$prompt" all "${menu_options[@]}")" || exit 1
    read -ra menu_indices <<< "$reply"
}

function choose_apt_repo_packages() {
    local recipe="$1" name label prompt reply index
    local -n menu_available="$2" menu_labels="$3" menu_versions="$4" menu_selected="$5"
    local -a labels=() indices=()
    ((${#menu_available[@]})) || return 0
    for name in "${menu_available[@]}"; do
        label="${menu_labels[$name]}"
        [[ ! $label ]] || label="$(gettext -- "$label")"
        labels+=("$name (${menu_versions[$name]})${label:+ — $label}")
    done
    printf -v prompt $"Packages from %s" "$recipe"
    reply="$(recipe_decision select "$prompt" repository "${labels[@]}")" || exit 1
    read -ra indices <<< "$reply"
    for index in "${indices[@]}"; do menu_selected+=("${menu_available[index-1]}"); done
}

function lock() {
    local directory="$1"
    mkdir -p -m 755 "$directory" || return 1
    exec {operation_lock}> "$directory/workflow.lock" || return 1
    flock "$operation_lock"
}

case "$operation" in
    install|install-requests|upgrade|catalog-add|catalog-remove|repository-install|qa|mark)
        ((EUID == 0)) && lock /run/debstall || exit 1 ;;
    remove)
        ((dry_run)) || { ((EUID == 0)) && lock /run/debstall; } || exit 1 ;;
esac

case "$operation" in
    install)
        (($# == 1)) || exit 1
        ask $"Install recipe %s?" "$1" N
        ((answer)) || exit 1
        apt_update || exit 1
        build_output="$PWD"
        install_recipe_request "$1"
        ;;
    upgrade)
        (($# == 0)) || exit 1
        source "$SCRIPTDIR/scripts/upgrade.sh"
        ;;
    *) source "$SCRIPTDIR/scripts/host-commands.sh" "$operation" "$@" ;;
esac

#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

if ((EUID != 0)) || (($# < 4)); then
    printf '%s\n' 'The makedebpkg recipe worker requires a build environment.' >&2
    exit 1
fi

export SCRIPTDIR="$1" BUILD_WORK="$2"
mode="$3"
argument="$4"
export RECIPE_REPORT="${5:-}" CHILD="${6:-}" DEPENDENCY_RECORDS="${7:-}" RECIPE_SOURCE_BASE="${8:-}"
export METADIR="${BUILD_DEPENDENCY_METADATA:-$BUILD_WORK/metadata}" LOGDIR="$BUILD_WORK/log" STAGEDIR="$BUILD_WORK/stage"
export PACTMP="$BUILD_WORK" PACDIR="$BUILD_WORK/work" PACDEB_DIR="$BUILD_WORK/output"
export DEBSTALL_USER="${SUDO_USER:-root}" DEBSTALL_DEBUG="${DEBSTALL_DEBUG:-0}"
export DEBSTALL_VERBOSE="${DEBSTALL_VERBOSE:-true}" DEBSTALL_INSTALL=0
export TEXTDOMAIN=debstall TEXTDOMAINDIR=/usr/share/locale
if [[ ${DEBSTALL_IN_CLEAN_BUILD:-} == 1 ]]; then
    export DEBSTALL_USER=root NOSANDBOX=true DISABLE_PROMPTS=yes DEBIAN_FRONTEND=noninteractive
    export DEBSTALL_SUPPRESS_SOLUTIONS=true NO_COLOR=1
fi
if [[ $mode == inspect ]]; then
    # Keep stdout exclusively for the metadata document.
    exec 3>&1 1>&2
fi
printf -v LOGFILE '%s/%(%F_%T)T.log' "$LOGDIR" -1
export LOGFILE
mkdir -p "$METADIR" "$LOGDIR" "$STAGEDIR" "$PACDIR" "$PACDEB_DIR" || exit 1

source "$SCRIPTDIR/scripts/report.sh" || exit 1
source "$SCRIPTDIR/scripts/runtime.sh" || exit 1
def_colors
decl_scriptvars
{ export ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }

function ask() {
    local default="${*: -1}" reply=''
    answer=0
    if [[ ${DISABLE_PROMPTS:-no} != yes && -t 0 ]]; then
        local count=$(($# - 2))
        printf "$1" "${@:2:count}" >&2
        printf ' [%s] ' "$default" >&2
        read -r reply || return 1
    fi
    if [[ ${reply:-$default} == [Yy]* ]]; then answer=1; fi
    export answer
}

function select_options() {
    local message="$1" count="$2" kind="$3" choice number
    local -a choices=()
    if [[ ${DISABLE_PROMPTS:-no} != yes && -t 0 ]]; then
        printf '%s ' "$message" >&2
        read -ra choices || return 1
    else
        mapfile -t choices < <(seq "$count")
    fi
    local destination="${PACDIR}-selectopts-$kind-${pkgbase:-$pacname}"
    if [[ $kind == optdeps ]]; then destination="${PACDIR}-selectopts-$kind-$pacname"; fi
    {
        if [[ ${choices[0]:-} == [Nn] || ${choices[0]:-} == 0 ]]; then
            printf '0'
        elif [[ ! ${choices[0]:-} || ${choices[0]} == [Yy] ]]; then
            seq -s ' ' "$count"
        else
            for choice in "${choices[@]}"; do
                [[ $choice =~ ^[0-9]{1,6}$ ]] || continue
                number=$((10#$choice))
                ((number > 0 && number <= count)) && printf '%s ' "$number"
            done
        fi
        printf '\n'
    } > "$destination"
}

source "$SCRIPTDIR/scripts/error-log.sh" || exit 1
source "$SCRIPTDIR/scripts/bwrap.sh" || exit 1

if [[ $mode == host && $DEPENDENCY_RECORDS ]]; then
    for record in "$DEPENDENCY_RECORDS/"*; do
        [[ -f $record && ! -L $record ]] || continue
        install -m644 -- "$record" "$METADIR/${record##*/}" || exit 1
    done
fi

case "$mode" in
    build|host|inspect)
        [[ -f $argument && $argument == /*.pacscript ]] || exit 1
        export local=yes PKGPATH="${argument%/*}"
        export PACKAGE="${argument##*/}"
        PACKAGE="${PACKAGE%.pacscript}"
        ;;
    dependency)
        [[ ${DEBSTALL_IN_CLEAN_BUILD:-} == 1 ]] || exit 1
        package_url="$(recipe_dependency_url "$argument")" || exit 1
        export local=yes DEBSTALL_INSTALL=1
        export PKGPATH="$BUILD_WORK/recipe" PACKAGE="${argument%%@*}"
        PACKAGE="${PACKAGE%%:*}"
        if [[ ${argument%%@*} == *:* ]]; then
            CHILD="${argument%%@*}"
            CHILD="${CHILD#*:}"
        fi
        RECIPE_SOURCE_BASE="${package_url%/*}"
        mkdir -p "$PKGPATH" || exit 1
        curl -fsSL -- "$package_url" -o "$PKGPATH/$PACKAGE.pacscript" || exit 1
        ;;
    *) exit 1 ;;
esac
export RECIPE_WORKER_MODE="$mode"
build_instance="${BUILD_WORK##*/}"
build_instance="${build_instance,,}"
export BUILD_DEP_PACKAGE="makedebpkg-deps-${build_instance//[^a-z0-9]/}"
if [[ $DEBSTALL_USER != root && $mode == host ]]; then
    chmod 755 "$BUILD_WORK" || exit 1
fi
printf '%s\n' "$BUILD_DEP_PACKAGE" > "$BUILD_WORK/build-dependency-package"
cd -- "$PKGPATH" || exit 1
source "$SCRIPTDIR/scripts/package-base.sh"

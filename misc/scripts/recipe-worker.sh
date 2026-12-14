#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

if ((EUID != 0)) || [[ ${DEBSTALL_IN_CLEAN_BUILD:-} != 1 || $# != 2 ]]; then
    printf '%s\n' 'The recipe worker requires an isolated Debstall build root.' >&2
    exit 1
fi

export SCRIPTDIR=/usr/share/debstall METADIR=/var/lib/debstall/metadata
export LOGDIR=/var/log/debstall/error_log STAGEDIR=/usr/src/debstall
export PACTMP=/tmp PACDIR=/tmp/debstall-work PACDEB_DIR="$PWD"
export DEBSTALL_USER=root DEBSTALL_DEBUG=0 DEBSTALL_VERBOSE=true
export NOSANDBOX=true DISABLE_PROMPTS=yes DEBIAN_FRONTEND=noninteractive
export DEBSTALL_SUPPRESS_SOLUTIONS=true NO_COLOR=1
printf -v LOGFILE '%s/%(%F_%T)T.log' "$LOGDIR" -1
export LOGFILE

source "$SCRIPTDIR/scripts/report.sh" || exit 1
source "$SCRIPTDIR/scripts/runtime.sh" || exit 1
def_colors
decl_scriptvars
{ export ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }

# Pacscripts can use these helpers under the same unattended defaults as -P.
function ask() {
    answer=0
    [[ ${*: -1} != Y ]] || answer=1
    export answer
}

function select_options() {
    seq -s ' ' 1 "$2" > "${PACDIR}-selectopts-$3-${pkgbase:-$pacname}"
}

source "$SCRIPTDIR/scripts/error-log.sh" || exit 1
source "$SCRIPTDIR/scripts/bwrap.sh" || exit 1

export type=install
case "$1" in
    build)
        [[ -f $2 && $2 == /*.pacscript ]] || exit 1
        export DEBSTALL_INSTALL=0 local=yes
        export PKGPATH="${2%/*}"
        PACKAGE="${2##*/}"
        export PACKAGE="${PACKAGE%.pacscript}"
        cd -- "$PKGPATH" || exit 1
        ;;
    find|dependency)
        request="${2%%@*}"
        [[ $request =~ ^([a-z0-9][a-z0-9.+-]*)(:([a-z0-9][a-z0-9.+-]*))?$ ]] || exit 1
        export PACKAGE="${BASH_REMATCH[1]}" CHILD="${BASH_REMATCH[3]}"
        if [[ -n $CHILD ]]; then
            PACKAGE+=":pkgbase"
            [[ $CHILD != pkgbase ]] || unset CHILD
        fi
        [[ $2 != *@* ]] || PACKAGE+="@${2#*@}"
        export DEBSTALL_INSTALL=1 local=no
        source "$SCRIPTDIR/scripts/search.sh" || exit 1
        [[ $1 != find ]] || exit 0
        export PACKAGE="${PACKAGE/:pkgbase/}"
        repo.specify "$REPO"
        export URL="$REPO/packages/$PACKAGE/$PACKAGE.pacscript"
        source "$SCRIPTDIR/scripts/get-pacscript.sh" || exit 1
        ;;
    *) exit 1 ;;
esac
apt_update
run_host_recipe

#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function search_packages() {
    local query="$1" rows='' row
    if [[ $query != recipe:* && $query != *@* ]]; then
        rows="$(/usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" \
            apt-search "$search_mode" "${query#apt:}")" || return 1
        if [[ $rows ]]; then
            while IFS= read -r row; do printf '%s @ APT\n' "$row"; done <<< "$rows"
        fi
    fi
    if [[ $query != apt:* ]]; then
        export SEARCH="${query#recipe:}"
        [[ $search_mode != description ]] || DESCON=true
        [[ ! $rows ]] || DEBSTALL_ALLOW_EMPTY_SEARCH=yes
        if (source "$SCRIPTDIR/scripts/search.sh"); then return 0; fi
    fi
    [[ $rows ]]
}

function recipe_details() {
    local query="$1" name origin
    export INFOQUERY="$query"
    name="${query%%@*}"
    origin="${query#"$name"}"
    unset CHILD
    if [[ $name == *:* ]]; then
        export CHILD="${name#*:}"
        name="${name%:*}:pkgbase"
        [[ $CHILD != pkgbase ]] || unset CHILD
    fi
    export PACKAGE="$name$origin"
    SEARCHINFO=true
    source "$SCRIPTDIR/scripts/search.sh"
}

function download_recipes() {
    local request
    for request; do
        (
            export PACKAGE="$request" type=download
            source "$SCRIPTDIR/scripts/search.sh" || exit 1
            repo.specify "$REPO"
            local name="${PACKAGE%:*}"
            export URL="$REPO/packages/$name/$name.pacscript"
            source "$SCRIPTDIR/scripts/get-pacscript.sh" || exit 1
            fancy_message info $"%b pacscript is downloaded to %b" "$name" "$PWD/$name.pacscript"
        ) || return 1
    done
}

function catalog_change() {
    local operation="$1"
    REPO="${2%/}"
    ALIAS="${3#@}"
    REPOCMD="${operation#catalog-}"
    [[ $REPO && ( ! $ALIAS || $ALIAS =~ ^[a-zA-Z0-9_-]+$ ) ]] || return 1
    if [[ ! -e $SCRIPTDIR/repo/debstallrepo ]]; then
        mkdir -p -- "$SCRIPTDIR/repo" || return 1
        printf '%s\n' 'https://raw.githubusercontent.com/Xdavius/debstall-recipes/main' > "$SCRIPTDIR/repo/debstallrepo" || return 1
    fi
    source "$SCRIPTDIR/scripts/add-repo.sh"
}

operation="$1"
shift
case "$operation" in
    install-requests) install_requests "$@" ;;
    repository-install)
        source "$SCRIPTDIR/scripts/apt-repo.sh" || return 1
        apt_repo_select_packages "$@"
        ;;
    remove)
        source "$SCRIPTDIR/scripts/package-groups.sh" || return 1
        status=0
        for requested; do
            package_group_remove "$requested" "$restore" "$dry_run" || status=1
        done
        return "$status"
        ;;
    list-upgrades)
        LIST_ONLY=true
        source "$SCRIPTDIR/scripts/upgrade.sh"
        ;;
    search) search_packages "$1" ;;
    details) recipe_details "$1" ;;
    download) download_recipes "$@" ;;
    catalog-add|catalog-remove) catalog_change "$operation" "$@" ;;
    mark)
        if [[ $2 != hold && $2 != unhold ]]; then
            fancy_message error $"'%b' is not a valid option, use '%b' or '%b'" "$2" hold unhold
            return 1
        fi
        /usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" mark "$METADIR" "$1" "$2"
        ;;
    qa)
        if [[ $1 =~ ^([a-zA-Z0-9_.-]+)(#([0-9]+))(@(.+))?$ ]]; then
            PACKAGE="${BASH_REMATCH[1]}" PRNUM="${BASH_REMATCH[3]}" METAURL="${BASH_REMATCH[5]}"
        elif [[ $1 =~ ^([a-zA-Z0-9_.-]+)@(.+)#([0-9]+)$ ]]; then
            PACKAGE="${BASH_REMATCH[1]}" PRNUM="${BASH_REMATCH[3]}" METAURL="${BASH_REMATCH[2]}"
        else
            fancy_message error $"Invalid argument '%s'" "$1"
            return 1
        fi
        source "$SCRIPTDIR/scripts/quality-assurance.sh"
        ;;
    *) return 1 ;;
esac

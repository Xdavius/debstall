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

# This script searches for packages in all repos saved on debstallrepo

{ ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }

# shellcheck source=./misc/scripts/manage-repo.sh
source "${SCRIPTDIR}/scripts/manage-repo.sh" || {
    fancy_message error $"Could not find manage-repo.sh"
    { ignore_stack=true; return 1; }
}

if [[ -n $UPGRADE ]]; then
    [[ ! -f "${PACDIR}-pacdeps-${PACKAGE%@*}" ]] && PACKAGE="${i}"
    [[ -n ${_pkgbase} ]] && PACKAGE="${_pkgbase}:${PACKAGE}"
fi

if [[ -z ${SEARCH} ]]; then
    unset DESCON
fi

if [[ -z ${INFOQUERY} ]]; then
    unset SEARCHINFO
fi

function catalog_search() {
    local catalog="$1" pattern="$2" mode=name
    local -a masked=()
    getMasks masked
    [[ ! ${DESCON} ]] || mode=description
    python3 -IB "$SCRIPTDIR/libdebstall/catalog_adapter.py" "$mode" "$catalog" "$pattern" "${masked[@]}"
}

function catalog_search_line() {
    local row="$1" origin="$2" identifier="${1%%$'\t'*}"
    if [[ ${DESCON} ]]; then
        printf '%b%s %b-%b %s %b@ %b%b %b\n' \
            "$GREEN" "$identifier" "$BLUE" "$NC" "${row#*$'\t'}" "$PURPLE" "$CYAN" "$origin" "$NC"
    else
        printf '%b%s %b@ %b%b %b\n' "$GREEN" "$identifier" "$PURPLE" "$CYAN" "$origin" "$NC"
    fi
}

function catalog_details() {
    python3 -IB "$SCRIPTDIR/libdebstall/catalog_adapter.py" details "$1" "$2"
}

# Repo specific search
if [[ $SEARCH == *@* ]] || [[ $PACKAGE == *@* ]]; then
    if [[ -n $SEARCH ]]; then
        REPONAME=${SEARCH#*@}
        SEARCH=${SEARCH%%@*}
    else
        REPONAME=${PACKAGE#*@}
        PACKAGE=${PACKAGE%%@*}
    fi
    if ! [[ ${REPONAME} =~ "://" ]] && [[ ${REPONAME} != "/"* && ${REPONAME} != "~"* && ${REPONAME} != "."* ]] && \
        [[ ${REPONAME} != "github:"* && ${REPONAME} != "gitlab:"* && ${REPONAME} != "sourcehut:"* && ${REPONAME} != "codeberg:"* ]]; then
        REPONAME="$(repo.get_where alias "${REPONAME}")"
    fi
    if [[ $REPONAME == "file://"* ]] || [[ $REPONAME == "/"* ]] || [[ $REPONAME == "~"* ]] || [[ $REPONAME == "."* ]]; then
        repo.get_path "${REPONAME}" REPONAME
    else
        repo.specify "$REPONAME"
        REPONAME="$URLNAME"
    fi

    while IFS= read -r URL; do
        URL="$(repo.format "${URL}")"
        repo.specify "$URL"
        if [[ $URLNAME == "$REPONAME" ]]; then
            if [[ -n $SEARCH ]]; then
                mapfile -t PACKAGELIST < <(catalog_search "$URL" "$SEARCH")
            else
                mapfile -t PACKAGELIST < <(curl -s -- "$URL"/packagelist)
                any_masks=()
                getMasks any_masks
                if ((${#any_masks[@]} != 0)); then
                    mask_itr=0
                    for pkg in "${PACKAGELIST[@]}"; do
                        if array.contains any_masks "${pkg}"; then
                            unset "PACKAGELIST[$mask_itr]"
                        fi
                        { ignore_stack=true; ((mask_itr++)); }
                    done
                    PACKAGELIST=("${PACKAGELIST[@]}")
                    unset mask_itr
                fi
            fi
            if [[ -n $SEARCH ]]; then
                IDXSEARCH="${!PACKAGELIST[*]}"
            elif [[ ${SEARCHINFO} && -n ${CHILD} ]]; then
                IDXSEARCH=$(printf '%s\n' "${PACKAGELIST[@]}" |
                    awk -v name="${INFOQUERY%%@*}" '$1 == name {print NR-1}')
            else
                if [[ -n ${CHILD} ]]; then
                    IDXSEARCH=$(printf "%s\n" "${PACKAGELIST[@]}" | awk "\$1 ~ /^${PACKAGE:CHILD}$/ {print NR-1}")
                else
                    IDXSEARCH=$(printf "%s\n" "${PACKAGELIST[@]}" | awk "\$1 ~ /^${PACKAGE}$/ {print NR-1}")
                    if [[ -z $IDXSEARCH ]]; then
                        IDXSEARCH=$(printf "%s\n" "${PACKAGELIST[@]}" | awk "\$1 ~ /^${PACKAGE}:pkgbase$/ {print NR-1}")
                    fi
                fi
            fi
            _LEN=($IDXSEARCH)
            mapfile -t _LEN < <(printf "%s\n" "${_LEN[@]}" | sort -V)
            LEN=${#_LEN[@]}
            if ((LEN == 0)) || [[ -z ${_LEN[*]} ]]; then
                if [[ -n $SEARCH ]]; then
                    fancy_message warn $"There is no package with the name %b in the repo %b" "$IRed${SEARCH%%@*}$NC" "$CYAN$REPONAME$NC"
                else
                    fancy_message warn $"There is no package with the name %b in the repo %b" "$IRed${PACKAGE%%@*}$NC" "$CYAN$REPONAME$NC"
                fi
                error_log 3 "search $PACKAGE@$REPONAME"
                exit 1
            fi
            if [[ -n $SEARCH ]]; then
                searchedrepo="$(repo.parse "${URL}")"
                if [[ ${searchedrepo} =~ "#" ]]; then
                    searchedrepo="${searchedrepo%%#*}${YELLOW}#${searchedrepo##*#}${NC}"
                fi
                for ids in "${_LEN[@]}"; do
                    catalog_search_line "${PACKAGELIST[$ids]}" "$searchedrepo"
                done
                unset searchedrepo
            elif [[ ${SEARCHINFO} ]]; then
                INFORESULTS=()
                # shellcheck disable=SC2034
                mapfile -t PARTRESULTS < <(catalog_details "$URL" "${INFOQUERY%%@*}")
                if [[ -n ${PARTRESULTS[*]} ]]; then
                    searchedrepo="$(repo.parse "${URL}")"
                    if [[ ${searchedrepo} =~ "#" ]]; then
                        searchedrepo="${searchedrepo%%#*}${YELLOW}#${searchedrepo##*#}${NC}"
                    fi
                    PARTRESULTS=("${PURPLE}---${NC} ${CYAN}${searchedrepo}${NC} ${PURPLE}---${NC}" "${PARTRESULTS[@]}")
                    INFORESULTS+=("${PARTRESULTS[@]}")
                    unset searchedrepo
                fi
                if [[ -z ${INFORESULTS[*]} ]]; then
                    fancy_message error $"There is no package with the name %b in the repo %b" "$IRed${INFOQUERY%%@*}$NC" "$CYAN$REPONAME$NC"
                    error_log 3 "search $INFOQUERY"
                    exit 1
                fi
                for inres in "${INFORESULTS[@]}"; do
                    echo -e "${inres}"
                done
                unset INFORESULTS
            else
                export PACKAGE
                export REPO="$URL"
            fi
            return 0
        fi
    done < "${DEBSTALL_CATALOG_FILE:-$SCRIPTDIR/repo/debstallrepo}"

    fancy_message warn $"%b is not on your repo list or does not exist" "$IRed$REPONAME$NC"
    error_log 3 "search $PACKAGE@$REPONAME"
    exit 1
fi

if [[ -n ${SEARCH} ]]; then
    searchout=()
    while IFS= read -r URL; do
        URL="$(repo.format "${URL}")"
        [[ -n $URL ]] || continue
        mapfile -t PACKAGELIST < <(catalog_search "$URL" "$SEARCH")
        IDXSEARCH="${!PACKAGELIST[*]}"
        _LEN=($IDXSEARCH)
        mapfile -t _LEN < <(printf "%s\n" "${_LEN[@]}" | sort -V)
        LEN=${#_LEN[@]}
        if ((LEN == 0)) || [[ -z ${_LEN[*]} ]]; then
            continue
        fi
        searchedrepo="$(repo.parse "${URL}")"
        if [[ ${searchedrepo} =~ "#" ]]; then
            searchedrepo="${searchedrepo%%#*}${YELLOW}#${searchedrepo##*#}${NC}"
        fi
        for ids in "${_LEN[@]}"; do
            searchout+=("$(catalog_search_line "${PACKAGELIST[$ids]}" "$searchedrepo")")
        done
        unset searchedrepo
    done < "${DEBSTALL_CATALOG_FILE:-$SCRIPTDIR/repo/debstallrepo}"
    mapfile -t searchout < <(printf "%s\n" "${searchout[@]}" | sort -V)
    LEN=${#searchout[@]}
    if ((LEN == 0)) || [[ -z ${searchout[*]} ]]; then
        [[ ${DEBSTALL_ALLOW_EMPTY_SEARCH:-} != yes ]] || return 0
        fancy_message warn $"There is no package with the name %b" "$IRed${SEARCH%%@*}$NC"
        exit 1
    fi
    for s in "${searchout[@]}"; do
        printf '%s\n' "$s"
    done
    unset searchout
    return 0
fi

# Makes array of packages and array
# of their respective URL's
PACKAGELIST=()
URLLIST=()
while IFS= read -r URL; do
    URL="$(repo.format "${URL}")"
    if [[ ${URL} == "/"* ]] || [[ ${URL} == "~"* ]] || [[ ${URL} == "."* ]]; then
        URL="file://$(readlink -f -- "$URL")"
    elif [[ ${URL} == "file://"* && ${URL} == *"/~/"* ]]; then
        URL="${URL/'~'/$HOME}"
    fi
    URL="$(repo.format "${URL}")"
    if ((REPOMSG!=1)); then
        if [[ -z ${URL} ]]; then
            fancy_message error $"Debstall repo line improperly formatted: %b" "${CYAN}${URL}${NC}"
            fancy_message warn $"You can remove or fix the URL by editing %b" "$CYAN$SCRIPTDIR/repo/debstallrepo$NC"
            REPOMSG=1
            continue
        elif ! check_url "${URL}/packagelist"; then
            fancy_message error $"Cannot connect to Debstall repo: %b" "${CYAN}${URL}${NC}"
            fancy_message warn $"You can remove or fix the URL by editing %b" "$CYAN$SCRIPTDIR/repo/debstallrepo$NC"
            REPOMSG=1
            continue
        fi
    fi
    mapfile -t PARTIALLIST < <(curl -s -- "$URL"/packagelist)
    URLLIST+=("${PARTIALLIST[@]/*/$URL}")
    PACKAGELIST+=("${PARTIALLIST[@]}")
    unset PARTIALLIST
done < "${DEBSTALL_CATALOG_FILE:-$SCRIPTDIR/repo/debstallrepo}"

if ((REPOMSG==1)); then
    exit 1
fi

# Remove any `mask` from output
any_masks=()
getMasks any_masks
if ((${#any_masks[@]} != 0)); then
    mask_itr=0
    for pkg in "${PACKAGELIST[@]}"; do
        if array.contains any_masks "${pkg}"; then
            unset "PACKAGELIST[$mask_itr]"
            unset "URLLIST[$mask_itr]"
        fi
        { ignore_stack=true; ((mask_itr++)); }
    done
    PACKAGELIST=("${PACKAGELIST[@]}")
    URLLIST=("${URLLIST[@]}")
    unset mask_itr
fi

# Gets index of packages that the search returns
# Complete name if downloading, upgrading, installing or reading metadata.
if [[ ${SEARCHINFO} && -n ${CHILD} ]]; then
    IDXSEARCH=$(printf '%s\n' "${PACKAGELIST[@]}" |
        awk -v name="$INFOQUERY" '$1 == name {print NR-1}')
elif [[ -n ${CHILD} ]]; then
    IDXSEARCH=$(printf "%s\n" "${PACKAGELIST[@]}" | awk "\$1 ~ /^${PACKAGE:CHILD}$/ {print NR-1}")
else
    IDXSEARCH=$(printf "%s\n" "${PACKAGELIST[@]}" | awk "\$1 ~ /^${PACKAGE}$/ {print NR-1}")
    if [[ -z $IDXSEARCH ]]; then
        IDXSEARCH=$(printf "%s\n" "${PACKAGELIST[@]}" | awk "\$1 ~ /^${PACKAGE}:pkgbase$/ {print NR-1}")
    fi
fi
_LEN=($IDXSEARCH)
mapfile -t _LEN < <(printf "%s\n" "${_LEN[@]}" | sort -V)
LEN=${#_LEN[@]}

# Check if there are results
if ((LEN == 0)) || [[ -z ${_LEN[*]} ]]; then
    fancy_message error $"There is no package with the name %b" "$IRed$PACKAGE$NC"
    error_log 3 "search $PACKAGE"
    exit 1
# Check if it's upgrading packages
elif [[ -n $UPGRADE ]]; then
    REPOS=()
    # Return list of repos with the package
    for IDX in "${_LEN[@]}"; do
        ! array.contains REPOS "${URLLIST[$IDX]}" && mapfile -t -O"${#REPOS[@]}" REPOS <<< "${URLLIST[$IDX]}"
    done
    export REPOS
    return 0
# check if we are looking at info
elif [[ ${SEARCHINFO} ]]; then
    INFORESULTS=()
    while IFS= read -r URL; do
        URL="$(repo.format "${URL}")"
        [[ -n $URL ]] || continue
        mapfile -t PARTRESULTS < <(catalog_details "$URL" "$INFOQUERY")
        if [[ -n ${PARTRESULTS[*]} ]]; then
            searchedrepo="$(repo.parse "${URL}")"
            if [[ ${searchedrepo} =~ "#" ]]; then
                searchedrepo="${searchedrepo%%#*}${YELLOW}#${searchedrepo##*#}${NC}"
            fi
            PARTRESULTS=("${PURPLE}---${NC} ${CYAN}${searchedrepo}${NC} ${PURPLE}---${NC}" "${PARTRESULTS[@]}")
            INFORESULTS+=("${PARTRESULTS[@]}")
            unset searchedrepo
        fi
    done < "${DEBSTALL_CATALOG_FILE:-$SCRIPTDIR/repo/debstallrepo}"
    if [[ -z ${INFORESULTS[*]} ]]; then
        fancy_message error $"There is no package with the name %b" "$IRed$INFOQUERY$NC"
        error_log 3 "search $INFOQUERY"
        exit 1
    fi
    for inres in "${INFORESULTS[@]}"; do
        echo -e "${inres}"
    done
    unset INFORESULTS
    return 0
# Options left: install or download
# Variable $type used for the prompt
else
    # If there is only one result, proceed
    if ((LEN == 1)); then
        export PACKAGE=${PACKAGELIST[$IDXSEARCH]}
        export REPO=${URLLIST[$IDXSEARCH]}
        return 0
        # If there are multiple results, ask
    else
        echo -e "There are $LEN package(s) with the name $GREEN$PACKAGE$NC."
        echo
        # Prefer the official Debstall recipes when configured.
        for IDX in "${_LEN[@]}"; do
            if [[ ${URLLIST[$IDX]} == 'https://raw.githubusercontent.com/Xdavius/debstall-recipes/main' ]]; then
                official_repo_idx=$IDX
                break
            fi
        done
        if [[ -n $official_repo_idx ]]; then
            # Overwrite last question
            ask $"%bDo you want to %s %b from the official repo?" "\e[1A\e[K" "$type" "$GREEN${PACKAGELIST[$IDX]}$NC" Y
            if ((answer == 1)); then
                export PACKAGE=${PACKAGELIST[$official_repo_idx]}
                export REPO=${URLLIST[$official_repo_idx]}
                unset official_repo_idx
                return 0
            fi
        fi
        # Ask about the remaining repositories.
        for IDX in "${_LEN[@]}"; do
            if [[ $IDX == "$official_repo_idx" ]]; then
                continue
            fi
            # Overwrite last question
            searchedrepo="$(repo.parse "${URLLIST[$IDX]}")"
            if [[ ${searchedrepo} =~ "#" ]]; then
                searchedrepo="${searchedrepo%%#*}${YELLOW}#${searchedrepo##*#}${NC}"
            fi
            ask $"%bDo you want to %s %b from the repo %b?" "\e[1A\e[K" "$type" "$GREEN${PACKAGELIST[$IDX]}$NC" "$CYAN${searchedrepo}$NC" Y
            unset searchedrepo
            if ((answer == 1)); then
                export PACKAGE=${PACKAGELIST[$IDX]}
                export REPO=${URLLIST[$IDX]}
                return 0
            fi
        done
    fi
fi

error_log 1 "search $PACKAGE"
return 1

# vim:set ft=sh ts=4 sw=4 et:

#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function install_recipe_request() (
    set -- --install "$1"
    unset CHILD PKGPATH
    if [[ ${2##*.} == "pacscript" || ${2##*.} == "pacscript:"* ]]; then
        if [[ ${2##*.} =~ ^pacscript(:([a-zA-Z0-9_.-]+))$ ]]; then
            export CHILD="${BASH_REMATCH[2]/\:/}"
            PACKAGE="${2%.pacscript:${CHILD}}"
        else
            PACKAGE="${2%.pacscript}"
        fi
        export PACKAGE="${PACKAGE##*/}"
        export type="install"
        export local="yes"
        PKGPATH="${2%/*}"
        # Check if we need to cd into the directory first
        if [[ $PKGPATH == "." && ! -f "$PACKAGE".pacscript && -d $PACKAGE ]]; then
            cd "$PACKAGE"
        elif [[ -d $PKGPATH ]]; then
            cd "$PKGPATH"
        fi
        export PKGPATH="${PWD}"
        # Check if the file exist
        if [[ ! -f "$PACKAGE".pacscript ]]; then
            fancy_message error $"%s does not exist" "$2"
            return 1
        fi
    else
        export type="install"
        export local="no"
        if [[ $2 =~ ^([a-zA-Z0-9_.-]+)(:([a-zA-Z0-9_.-]+))(@(.+))$ ]]; then
            PACKAGE="${BASH_REMATCH[1]}:pkgbase"
            if [[ ${BASH_REMATCH[2]} == ":"* ]]; then
                CHILD="${BASH_REMATCH[2]/\:/}"
            else
                CHILD="${BASH_REMATCH[3]}"
            fi
            if [[ ${BASH_REMATCH[3]} =~ '@' ]]; then
                PACKAGE+="${BASH_REMATCH[3]}"
            elif [[ -n ${BASH_REMATCH[5]} ]]; then
                PACKAGE+="@${BASH_REMATCH[5]}"
            fi
        elif [[ $2 =~ ^([a-zA-Z0-9_.-]+)(@(.+))$ ]]; then
            PACKAGE="${2}"
        elif [[ ${2} =~ ':' ]]; then
            PACKAGE="${2%:*}:pkgbase"
            CHILD="${2#*:}"
        else
            PACKAGE="${2}"
        fi

        [[ ${CHILD} == "pkgbase" ]] && unset CHILD
        export PACKAGE CHILD
        if [[ -z $PACKAGE ]]; then
            fancy_message error $"You failed to specify a package"
            exit 1
        fi

        if [[ -n $DEBSTALL_PAYLOAD && ! -f "${PACDIR}-pacdeps-${PACKAGE/:pkgbase/}" ]]; then
            export DEBSTALL_DOWNLOADER="payload"
            if [[ ! -f $DEBSTALL_PAYLOAD ]]; then
                fancy_message error $"Payload not found"
                exit 1
            fi
        fi

        # Make the directory if not exist
        if [[ ! -e "$SCRIPTDIR/repo/" ]]; then
            sudo mkdir -p "$SCRIPTDIR/repo"
            sudo touch "$SCRIPTDIR/repo/debstallrepo"
            return 1
        fi

        # shellcheck source=./misc/scripts/search.sh
        if ! source "$SCRIPTDIR/scripts/search.sh"; then
            return 1
        fi
        export PACKAGE="${PACKAGE/:pkgbase/}"
        repo.specify "$REPO"
        # sanity write
        export REPO="${REPO}"
        export URL="${REPO}/packages/$PACKAGE/$PACKAGE.pacscript"

        # shellcheck source=./misc/scripts/get-pacscript.sh
        if ! source "$SCRIPTDIR/scripts/get-pacscript.sh"; then
            fancy_message error $"Failed to download the %b pacscript" "$GREEN$PACKAGE$NC"
            suggested_solution $"Confirm that the package exists by running '%b'" "${UCyan}debstall -S $PACKAGE${NC}" -- $"Check your internet connection"
            return 1
        fi
    fi
    selected_package="$PACKAGE"
    selected_recipe="${PKGPATH:-$PACDIR}/$PACKAGE.pacscript"
    # shellcheck source=./misc/scripts/source-install.sh
    source "$SCRIPTDIR/scripts/source-install.sh" || exit 1
    if recipe_uses_clean_build "$selected_recipe"; then
        if [[ -n ${CHILD:-} ]]; then
            fancy_message error $"Install the entire clean-build recipe %s" "$PACKAGE"
            exit 1
        fi
        source_repo=''
        [[ $local == yes ]] || source_repo="$REPO"
        install_debian_source_recipe "$selected_recipe" "$PACKAGE" "$source_repo" "$build_output" || exit 1
    elif ! run_host_recipe; then
        fancy_message error $"Failed to install %b" "$GREEN$PACKAGE$NC"
        if ! [[ -f "${PACDIR}-pacdeps-$PACKAGE" ]]; then
            sudo rm -rf "${PACDIR:?}"
        fi
        exit 1
    fi
    if ((DEBSTALL_INSTALL)) && [[ $selected_package == *-repo &&
        -r "$SCRIPTDIR/apt-repositories/$selected_package.list" ]]; then
        # shellcheck source=./misc/scripts/apt-repo.sh
        source "$SCRIPTDIR/scripts/apt-repo.sh" || exit 1
        apt_repo_select_packages "$selected_package" || exit 1
    fi
)

function install_requests() {
    local request provider rows kind first second apt_version apt_origin recipe_origin line
    local build_output="$PWD"
    local -a catalogs=()
    apt_update || return 1
    source "$SCRIPTDIR/scripts/manage-repo.sh" || return 1
    if [[ -r $SCRIPTDIR/repo/debstallrepo ]]; then
        while IFS= read -r line || [[ -n $line ]]; do
            line="$(repo.format "$line")"
            [[ -z $line ]] || catalogs+=("$line")
        done < "$SCRIPTDIR/repo/debstallrepo"
    fi
    for request in "$@"; do
        provider=recipe
        case "$request" in
            apt:*)
                if ((!DEBSTALL_INSTALL)); then
                    fancy_message error $"Build-only mode requires a recipe"
                    return 1
                fi
                provider=apt
                request="${request#apt:}"
                ;;
            recipe:*) request="${request#recipe:}" ;;
            *@*|*:*|*.pacscript|*/*) ;;
            *)
                if ((DEBSTALL_INSTALL)); then
                    rows="$(/usr/bin/python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" apt-provider \
                        "$METADIR" "$request" "${catalogs[@]}")" || return 1
                    apt_version=''
                    recipe_origin=''
                    while IFS=$'\t' read -r kind first second; do
                        case "$kind" in
                            apt) apt_version="$first"; apt_origin="$second" ;;
                            recipe) recipe_origin="${recipe_origin:-$first}" ;;
                        esac
                    done <<< "$rows"
                    if [[ -n $apt_version && -n $recipe_origin ]]; then
                        fancy_message info $"%s is available from APT (%s, %s) and as a Debstall recipe (%s)" \
                            "$request" "$apt_version" "$apt_origin" "$recipe_origin"
                        if [[ ${DISABLE_PROMPTS:-no} == yes || ( ! -t 0 && ! ${DEBSTALL_DECISION_FD:-} ) ]]; then
                            fancy_message error $"Choose apt:%s or recipe:%s" "$request" "$request"
                            return 1
                        fi
                        ask $"Install %s from APT? (N selects the recipe)" "$request" Y
                        ((answer == 0)) || provider=apt
                    elif [[ -n $apt_version ]]; then
                        provider=apt
                    fi
                fi
                ;;
        esac
        if [[ $provider == apt ]]; then
            apt_package_transaction apply install "$request" || return $?
        else
            install_recipe_request "$request" || return $?
        fi
    done
}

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

{ ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }

# shellcheck source=./misc/scripts/dep-tree.sh
source "${SCRIPTDIR}/scripts/dep-tree.sh" || {
    fancy_message error $"Could not load dep-tree.sh"
    { ignore_stack=true; return 1; }
}

# shellcheck source=./misc/scripts/fetch-sources.sh
source "${SCRIPTDIR}/scripts/fetch-sources.sh" || {
    fancy_message error $"Could not find fetch-sources.sh"
    { ignore_stack=true; return 1; }
}

# shellcheck source=./misc/scripts/srcinfo.sh
source "${SCRIPTDIR}/scripts/srcinfo.sh" || {
    fancy_message error $"Could not find srcinfo.sh"
    { ignore_stack=true; return 1; }
}

# shellcheck source=./misc/scripts/manage-repo.sh
source "${SCRIPTDIR}/scripts/manage-repo.sh" || {
    fancy_message error $"Could not find manage-repo.sh"
    { ignore_stack=true; return 1; }
}

# shellcheck source=./misc/scripts/repo-upgrade.sh
source "${SCRIPTDIR}/scripts/repo-upgrade.sh" || return 1

export UPGRADE="yes"
CARCH="$(dpkg --print-architecture)"
case ${CARCH} in
    i386) AARCH='i686' ;;
    armhf) AARCH='armv7h' ;;
    *) AARCH="${HOSTTYPE}" ;;
esac
CDISTRO="$(set_distro)"
CDNUM="$(set_distro number)"
DISTRO="$(set_distro parent)"
DNUM="$(set_distro parent number)"
KVER="$(uname -r)"
export CARCH AARCH CDISTRO CDNUM DISTRO DNUM KVER

fancy_message info $"Checking for updates"

catalogs=()
while IFS= read -r line || [[ -n $line ]]; do
    catalog="$(repo.format "$line")"
    [[ -z $catalog ]] || catalogs+=("$catalog")
done < "$SCRIPTDIR/repo/debstallrepo"

function read_upgrade_plan() {
    python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" upgrade "$1" "$METADIR" \
        "$CARCH" "$AARCH" "$CDISTRO" "$CDNUM" "$DISTRO" "$DNUM" "${catalogs[@]}"
}

function verify_upgrade_candidate() {
    python3 -IB "$SCRIPTDIR/libdebstall/planning_adapter.py" verify-update \
        "$CARCH" "$AARCH" "$CDISTRO" "$CDNUM" "$DISTRO" "$DNUM" "$@"
}

phase=all
repo_upgrades_available=false
repo_upgrades_applied=false
if [[ ! ${LIST_ONLY:-} ]]; then
    # Refresh the indexes after bootstraps and then calculate ordinary updates.
    mkdir -p "$PACDIR" || return 1
    repo_plan="$(read_upgrade_plan repositories)" || return 1
    upgrade_repository_recipes "$repo_plan" || return 1
    $repo_upgrades_applied || refresh_apt_indexes || return 1
    phase=recipes
fi

updates="$(read_upgrade_plan "$phase")" || return 1
apt_preview=''
if [[ ${LIST_ONLY:-} ]]; then
    apt_preview="$(apt_package_transaction preview upgrade)" || return 1
    [[ -z $apt_preview ]] || printf '%s\n' "$apt_preview"
fi
upgrade=()
declare -A remotes=() bases=() planned_versions=() target_versions=() planned_arches=() issue_reported=() completed_groups=()
while IFS=$'\t' read -r kind base package installed candidate catalog architectures; do
    case "$kind" in
        repo)
            repo_upgrades_available=true
            fancy_message info $"APT repository %s can be upgraded from %s to %s (%s)" \
                "$base" "$installed" "$candidate" "$catalog"
            ;;
        recipe)
            upgrade+=("$package")
            remotes["$package"]="$catalog"
            bases["$package"]="$base"
            planned_versions["$package"]="$installed"
            target_versions["$package"]="$candidate"
            planned_arches["$package"]="$architectures"
            updaterepo="$(repo.parse "$catalog")"
            if [[ $updaterepo == *'#'* ]]; then
                updaterepo="${updaterepo%%#*}${YELLOW}#${updaterepo##*#}${NC}"
            fi
            printf "\t%s%s%s @ %s%s%s ( %s%s%s -> %s%s%s )\n" \
                "$GREEN" "$package" "$PURPLE" "$CYAN" "$updaterepo" "$NC" \
                "$BLUE" "$installed" "$NC" "$BLUE" "$candidate" "$NC"
            ;;
        issue)
            issue_key="$base:$package"
            [[ ! ${issue_reported[$issue_key]:-} ]] || continue
            issue_reported["$issue_key"]=1
            case "$package" in
                incompatible_*) fancy_message warn $"No compatible version of repository recipe %s was found for %s" "$base" "$CDISTRO" ;;
                debian_source_version_unknown) fancy_message warn $"Cannot determine the update version of Debian source recipe %s" "$base" ;;
                *) fancy_message warn $"Cannot determine an update for recipe %s (%s)" "$base" "$package" ;;
            esac
            ;;
    esac
done <<< "$updates"

if (("${#upgrade[@]}" == 0)); then
    if [[ ${LIST_ONLY:-} && -z $apt_preview ]] && ! $repo_upgrades_available && (("${#issue_reported[@]}" == 0)); then
        fancy_message info $"Nothing to upgrade"
    fi
    if [[ ! ${LIST_ONLY:-} ]]; then
        apt_package_transaction apply upgrade || return 1
    fi
    return 0
fi
printf '\nUpgradable: %s\n' "${#upgrade[@]}"
[[ ! ${LIST_ONLY:-} ]] || return 0

dep_tree.loop_traits update_order "${upgrade[@]}"
dep_tree.trim_pacdeps update_order
export local=no
cd "$PACDIR" || return 1
# shellcheck source=./misc/scripts/source-install.sh
source "$SCRIPTDIR/scripts/source-install.sh" || return 1
for to_upgrade in "${update_order[@]}"; do
    PACKAGE="${bases[$to_upgrade]}"
    [[ ! ${completed_groups[$PACKAGE]:-} ]] || continue
    ask $"Do you want to upgrade %b?" "${GREEN}${to_upgrade}${NC}" Y
    ((answer != 0)) || continue
    current="$(sed -n 's/^_version="\([^"]*\)"$/\1/p' "$METADIR/$to_upgrade")"
    if [[ $current != "${planned_versions[$to_upgrade]}" ]]; then
        fancy_message error $"Installed version of %s changed during preparation" "$to_upgrade"
        return 1
    fi

    if ! verify_upgrade_candidate "${remotes[$to_upgrade]}" "$PACKAGE" \
        "${target_versions[$to_upgrade]}" "${planned_arches[$to_upgrade]}"; then
        fancy_message error $"The update candidate for %s changed during preparation" "$to_upgrade"
        return 1
    fi

    export PACKAGE REPO="${remotes[$to_upgrade]}"
    unset CHILD PKGPATH
    [[ $PACKAGE == "$to_upgrade" ]] || export CHILD="$to_upgrade"
    export URL="$REPO/packages/$PACKAGE/$PACKAGE.pacscript"
    # shellcheck source=./misc/scripts/get-pacscript.sh
    if ! source "$SCRIPTDIR/scripts/get-pacscript.sh"; then
        fancy_message error $"Failed to download the %b pacscript" "${GREEN}${PACKAGE}${NC}"
        return 1
    fi
    if recipe_uses_clean_build "$PACDIR/$PACKAGE.pacscript"; then
        install_debian_source_recipe "$PACDIR/$PACKAGE.pacscript" \
            "$PACKAGE" "$REPO" "$PWD" "${planned_arches[$to_upgrade]}" \
            "$to_upgrade" "${target_versions[$to_upgrade]}" || return 1
        completed_groups["$PACKAGE"]=1
    else
        run_host_recipe || return 1
    fi
done
apt_package_transaction apply upgrade
# vim:set ft=sh ts=4 sw=4 et:

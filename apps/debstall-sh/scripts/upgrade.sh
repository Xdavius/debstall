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

# shellcheck source=./apps/debstall-sh/scripts/dep-tree.sh
source "${SCRIPTDIR}/scripts/dep-tree.sh" || {
    fancy_message error $"Could not load dep-tree.sh"
    { ignore_stack=true; return 1; }
}

source "${SCRIPTDIR}/scripts/repo-versions.sh" || return 1

# shellcheck source=./apps/debstall-sh/scripts/manage-repo.sh
source "${SCRIPTDIR}/scripts/manage-repo.sh" || {
    fancy_message error $"Could not find manage-repo.sh"
    { ignore_stack=true; return 1; }
}

# shellcheck source=./apps/debstall-sh/scripts/repo-upgrade.sh
source "${SCRIPTDIR}/scripts/repo-upgrade.sh" || return 1

function ver_compare() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local first second first_git='' second_git='' result
    first="${1#"${1/[0-9]*/}"}"
    second="${2#"${2/[0-9]*/}"}"
    if [[ ${first} =~ "~git" && ${second} =~ "~git" ]]; then
        first_git="${first#*~git}"; first="${first%~git*}"
        second_git="${second#*~git}"; second="${second%~git*}"
    fi
    if [[ -n ${second_git} && ${first_git} != "${second_git}" ]]; then
        result=0
    else
        { dpkg --compare-versions "${first}" lt "${second}"; result=$?; }
    fi
    { ignore_stack=true; return "${result}"; }
}

function calc_repo_ver() {
    local catalog="$1" recipe="$2" mode="${3:-}" index key value base='' pkgver='' pkgrel='' epoch=''
    local native_version='' native_source='' first_source=''
    local -a supported=() compatible_releases=() incompatible_releases=()
    unset comp_repo_ver comp_debian_source
    index="$(curl -fsSL -- "$catalog/packages/$recipe/.SRCINFO")" || return 1
    while IFS=$'\t' read -r key value; do
        case "$key" in
            pkgbase) base="$value" ;;
            arch) supported+=("$value") ;;
            compatible) compatible_releases+=("$value") ;;
            incompatible) incompatible_releases+=("$value") ;;
            pkgver) pkgver="$value" ;;
            pkgrel) pkgrel="$value" ;;
            epoch) epoch="$value" ;;
            debian_version) native_version="$value" ;;
            debian_source_package) native_source="$value" ;;
            source) first_source="${first_source:-$value}" ;;
        esac
    done < <(awk '
        /^[[:space:]]*pkgname[[:space:]]*=/ { exit }
        /^[[:space:]]*[a-z_]+[[:space:]]*=/ {
            split($0, pair, "=")
            key = pair[1]
            sub(/^[[:space:]]+/, "", key)
            sub(/[[:space:]]+$/, "", key)
            value = substr($0, index($0, "=") + 1)
            sub(/^[[:space:]]+/, "", value)
            sub(/[[:space:]]+$/, "", value)
            print key "\t" value
        }
    ' <<< "$index")
    [[ $base == "$recipe" && $pkgver ]] || return 1
    if [[ $mode == compatible ]]; then
        if { ((${#supported[@]})) && ! makedebpkg --target-matches arch "${supported[@]}" >/dev/null 2>&1; } ||
            { ((${#compatible_releases[@]})) && ! makedebpkg --target-matches compatible "${compatible_releases[@]}" >/dev/null 2>&1; } ||
            { ((${#incompatible_releases[@]})) && ! makedebpkg --target-matches incompatible "${incompatible_releases[@]}" >/dev/null 2>&1; }; then
            return 1
        fi
    fi
    if [[ $native_version ]]; then
        native_source="${native_source:-$recipe}"
        [[ $native_version =~ ^[0-9][a-zA-Z0-9:.+~-]*$ && $native_source =~ ^[a-z0-9][a-z0-9+.-]*$ ]] || return 1
        comp_repo_ver="$native_version"
        comp_debian_source="$native_source"
    else
        comp_repo_ver="$(makedebpkg --catalog-version "$recipe" "$pkgver" "$pkgrel" "$epoch" "$first_source")" || return 1
    fi
    [[ $comp_repo_ver =~ ^[0-9][a-zA-Z0-9:.+~_-]*$ ]]
}

# shellcheck source=./apps/debstall-sh/scripts/package-groups.sh
source "$SCRIPTDIR/scripts/package-groups.sh" || return 1
# shellcheck source=./apps/debstall-sh/scripts/source-install.sh
source "$SCRIPTDIR/scripts/source-install.sh" || return 1

export UPGRADE=yes
CDISTRO="$(awk -F= '
    $1 == "ID" { id = $2 }
    $1 == "VERSION_CODENAME" { codename = $2 }
    END { gsub(/"/, "", id); gsub(/"/, "", codename); print id ":" codename }
' /etc/os-release)"

function choose_recipe_upgrade() {
    local group="$1" spec="$2" installed="$3" clean="$4" origin="$5" branch="$6"
    local catalog source='' native=false version=''
    selected_version='' selected_catalog=''
    if [[ $clean == yes ]] && [[ ! $installed =~ -pacstall[0-9]+(~git[a-zA-Z0-9_-]+)?$ ]]; then
        native=true
        source="$(dpkg-query -W -f='${source:Package}' -- "$spec" 2>/dev/null)" || return 1
    fi
    for catalog in "${catalogs[@]}"; do
        if ! calc_repo_ver "$catalog" "$group" compatible; then continue; fi
        if $native; then
            [[ ${comp_debian_source:-} == "$source" ]] || continue
        else
            [[ ! ${comp_debian_source:-} ]] || continue
        fi
        version="$comp_repo_ver"
        if [[ $version == "$installed" ]] &&
            { [[ $catalog == "${origin%/}" ]] ||
                (repo.unraw "$catalog"; [[ ${pURL:-} == "$origin" && ${pBRANCH:-} == "$branch" ]]); }; then
            return 1
        fi
        if [[ ! $selected_version ]] || dpkg --compare-versions "$selected_version" lt "$version"; then
            selected_catalog="$catalog"
            selected_version="$version"
        fi
    done
    if $native && [[ ! $selected_version && $source == "$group" ]]; then
        fancy_message warn $"Cannot determine the update version of Debian source recipe %s" "$group"
    fi
    [[ $selected_version ]] && ver_compare "$installed" "$selected_version"
}

function upgrade_recipes() {
    local rows="$1" base id spec version architecture catalog origin branch clean current selected_catalog selected_version kind want
    local has_updates=false package_group_snapshot="$1"
    local -a eligible=() ordered=()
    local -A clean_group=() held_group=() architectures=() planned_groups=() bases=() names=()
    local -A remotes=() installed_versions=() expected_versions=() installed_specs=()
    while IFS=$'\t' read -r base id spec version; do
        [[ $id && $base != *-repo ]] || continue
        kind="$(dpkg-query -W -f='${X-Debstall-Kind}' -- "$spec" 2>/dev/null)" || kind=''
        want="$(dpkg-query -W -f='${db:Status-Want}' -- "$spec" 2>/dev/null)" || want=''
        if [[ $kind == isolated ]] || grep -qs '^_debian_source_group="true"$' "$METADIR/$id"; then
            clean_group["$base"]=yes
            if [[ $want == hold ]] || grep -Eqs '^_upgrade=(false|"false")$' "$METADIR/$id"; then held_group["$base"]=yes; fi
            if [[ $spec == *:* ]]; then
                architecture="${spec##*:}"
                if [[ ,${architectures[$base]:-}, != *,"$architecture",* ]]; then
                    architectures["$base"]+="${architectures[$base]:+,}$architecture"
                fi
            fi
        fi
    done <<< "$rows"
    while IFS=$'\t' read -r base id spec version; do
        [[ $id && $base != *-repo && ! ${held_group[$base]:-} && ! ${planned_groups[$base]:-} ]] || continue
        want="$(dpkg-query -W -f='${db:Status-Want}' -- "$spec" 2>/dev/null)" || want=''
        if [[ $want == hold ]] || grep -Eqs '^_upgrade=(false|"false")$|^_apt_repo_uri=' "$METADIR/$id"; then continue; fi
        origin="$(dpkg-query -W -f='${X-Debstall-Catalog}' -- "$spec" 2>/dev/null)" || origin=''
        branch=''
        if [[ ! $origin && -f $METADIR/$id ]]; then
            origin="$(sed -nE 's/^_remoterepo="([^"]*)"$/\1/p' "$METADIR/$id")"
            branch="$(sed -nE 's/^_remotebranch="([^"]*)"$/\1/p' "$METADIR/$id")"
        fi
        clean="${clean_group[$base]:-no}"
        if ! choose_recipe_upgrade "$base" "$spec" "$version" "$clean" "$origin" "$branch"; then continue; fi
        if [[ ! ${remotes[$id]:-} ]]; then
            eligible+=("$id")
            has_updates=true
            if [[ $clean == yes ]]; then planned_groups["$base"]=1; fi
            bases["$id"]="$base"
            names["$id"]="${spec%%:*}"
            installed_specs["$id"]="$spec"
            installed_versions["$id"]="$version"
            expected_versions["$id"]="$selected_version"
            remotes["$id"]="$selected_catalog"
            fancy_message info $"%s can be upgraded from %s to %s (%s)" "$id" "$version" "$selected_version" "$selected_catalog"
        fi
    done <<< "$rows"

    [[ ! ${LIST_ONLY:-} ]] && $has_updates || return 0
    dep_tree.loop_traits ordered "${eligible[@]}"
    for id in "${ordered[@]}"; do
        [[ ${remotes[$id]:-} ]] || continue
        ask $"Do you want to upgrade %b?" "$id" Y
        ((answer != 0)) || continue
        current="$(dpkg-query -W -f='${db:Status-Status}\t${Version}' -- "${installed_specs[$id]}" 2>/dev/null)" || current=''
        if [[ $current != installed$'\t'"${installed_versions[$id]}" ]]; then
            fancy_message error $"Installed version of %s changed during preparation" "$id"
            return 1
        fi
        base="${bases[$id]}"
        catalog="${remotes[$id]}"
        if ! calc_repo_ver "$catalog" "$base" compatible || [[ $comp_repo_ver != "${expected_versions[$id]}" ]]; then
            fancy_message error $"The update candidate for %s changed during preparation" "$base"
            return 1
        fi
        (
            export PACKAGE="$base" REPO="$catalog" local=no type=install
            export URL="$catalog/packages/$base/$base.pacscript"
            unset CHILD PKGPATH
            repo.specify "$REPO"
            source "$SCRIPTDIR/scripts/get-pacscript.sh" || exit 1
            if ! recipe_uses_clean_build "$PACDIR/$base.pacscript" && [[ $id != "$base" ]]; then
                export CHILD="$id"
            fi
            install_debian_source_recipe "$PACDIR/$base.pacscript" "$base" "$catalog" "$PWD"                 "${names[$id]}" "${expected_versions[$id]}" "${architectures[$base]:-}"
        ) || return 1
        current="$(dpkg-query -W -f='${db:Status-Status}\t${Version}' -- "${installed_specs[$id]}" 2>/dev/null)" || current=''
        if [[ $current != installed$'\t'"${expected_versions[$id]}" ]]; then
            fancy_message error $"Could not verify the upgraded version of %s" "$id"
            return 1
        fi
    done
}

fancy_message info $"Checking for updates"
mkdir -p "$PACDIR" || return 1
members="$(package_group_members)" || return 1
repo_upgrades_available=false
repo_upgrades_applied=false
repository_packages=()
declare -A seen_repositories=()
while IFS=$'\t' read -r base id spec version; do
    [[ $id && $base == *-repo && $base == "$id" && ! ${seen_repositories[$base]:-} ]] || continue
    seen_repositories["$base"]=1
    repository_packages+=("$base")
done <<< "$members"
upgrade_repository_recipes "${repository_packages[@]}" || return 1
if [[ ! ${LIST_ONLY:-} ]] && ! $repo_upgrades_applied; then
    apt-get -o APT::Update::Error-Mode=any update || return 1
fi

catalogs=()
if [[ -r $SCRIPTDIR/repo/debstallrepo ]]; then
    while IFS= read -r line || [[ $line ]]; do
        catalog="$(repo.format "$line")"
        [[ ! $catalog ]] || catalogs+=("${catalog%/}")
    done < "$SCRIPTDIR/repo/debstallrepo"
fi
upgrade_recipes "$members" || return 1

if [[ ${LIST_ONLY:-} ]]; then
    apt-get -s --no-remove upgrade
else
    confirmation=()
    [[ ${DISABLE_PROMPTS:-no} != yes ]] || confirmation=(-y)
    apt-get "${confirmation[@]}" --no-remove upgrade
fi

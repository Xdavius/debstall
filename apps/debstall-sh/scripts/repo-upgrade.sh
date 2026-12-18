#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function install_repo_upgrade() (
    local recipe="$1" catalog="$2" expected_package="$3" expected_version="$4"
    export PACKAGE="$recipe" REPO="$catalog" local=no type=install
    export URL="$catalog/packages/$recipe/$recipe.pacscript"
    unset CHILD PKGPATH
    repo.specify "$REPO"
    # shellcheck source=./apps/debstall-sh/scripts/get-pacscript.sh
    source "$SCRIPTDIR/scripts/get-pacscript.sh" || return 1
    # shellcheck source=./apps/debstall-sh/scripts/source-install.sh
    source "$SCRIPTDIR/scripts/source-install.sh" || return 1
    install_debian_source_recipe "$PACDIR/$recipe.pacscript" "$recipe" "$catalog" "$PWD"         "$expected_package" "$expected_version"
)

function upgrade_repository_recipes() {
    local recipe catalog line file binary origin branch state installed want
    local preferred candidate_version candidate_catalog comp_repo_ver failed=false
    local package_pattern='^[a-z0-9][a-z0-9+.-]*$'
    local -a catalogs=() candidates=()
    if [[ -r "$SCRIPTDIR/repo/debstallrepo" ]]; then
        while IFS= read -r line || [[ -n $line ]]; do
            catalog="$(repo.format "$line")"
            [[ -z $catalog ]] || catalogs+=("${catalog%/}")
        done < "$SCRIPTDIR/repo/debstallrepo"
    fi

    for recipe in "$@"; do
        [[ $recipe =~ $package_pattern && $recipe == *-repo ]] || continue
        file="$METADIR/$recipe"
        binary="$recipe"
        origin="$(dpkg-query -W -f='${X-Debstall-Catalog}' -- "$binary" 2>/dev/null)" || origin=''
        branch=''
        if [[ -f $file && ! -L $file ]]; then
            if grep -Eq '^_upgrade=(false|"false")$' "$file"; then continue; fi
            binary="$(sed -nE 's/^_gives="([^"]*)"$/\1/p' "$file")"
            if [[ ! $origin ]]; then
                origin="$(sed -nE 's/^_remoterepo="([^"]*)"$/\1/p' "$file")"
                branch="$(sed -nE 's/^_remotebranch="([^"]*)"$/\1/p' "$file")"
            fi
        fi
        binary="${binary:-$recipe}"
        [[ $binary =~ $package_pattern ]] || continue
        state="$(dpkg-query -W -f='${db:Status-Status}|${Version}|${db:Status-Want}' "$binary" 2>/dev/null)" || continue
        IFS='|' read -r state installed want <<< "$state"
        [[ $state == installed && $installed && $want != hold ]] || continue

        preferred=''
        candidates=("${catalogs[@]}")
        for catalog in "${catalogs[@]}"; do
            if [[ $catalog == "${origin%/}" ]] ||
                (repo.unraw "$catalog"; [[ ${pURL:-} == "$origin" && ${pBRANCH:-} == "$branch" ]]); then
                preferred="$catalog"
                break
            fi
        done
        [[ -z $preferred ]] || candidates=("$preferred")

        candidate_version=''
        candidate_catalog=''
        for catalog in "${candidates[@]}"; do
            if calc_repo_ver "$catalog" "$recipe" compatible; then
                if [[ -z $candidate_version ]] || dpkg --compare-versions "$candidate_version" lt "$comp_repo_ver"; then
                    candidate_version="$comp_repo_ver"
                    candidate_catalog="$catalog"
                fi
            fi
        done
        if [[ -z $candidate_version ]]; then
            fancy_message warn $"No compatible version of repository recipe %s was found for %s" "$recipe" "$CDISTRO"
            continue
        fi
        repo_version_upgrade_available "$installed" "$candidate_version" || continue

        repo_upgrades_available=true
        fancy_message info $"APT repository %s can be upgraded from %s to %s (%s)" \
            "$recipe" "$installed" "$candidate_version" "$candidate_catalog"
        [[ ${LIST_ONLY:-} ]] && continue
        ask $"Do you want to upgrade APT repository %s?" "$recipe" Y
        ((answer != 0)) || continue
        if ! install_repo_upgrade "$recipe" "$candidate_catalog" "$binary" "$candidate_version"; then
            fancy_message error $"Could not upgrade APT repository %s" "$recipe"
            failed=true
            break
        fi
        state="$(dpkg-query -W -f='${db:Status-Status}\t${Version}' "$binary" 2>/dev/null)" || state=''
        IFS=$'\t' read -r state installed <<< "$state"
        # A legacy suffix can sort higher in dpkg even if the package was never replaced.
        if [[ $state != installed ]] ||
            [[ $candidate_version == *-debstall* && $installed =~ -pacstall[0-9]+$ ]] ||
            ! dpkg --compare-versions "$installed" ge "$candidate_version"; then
            fancy_message error $"Could not verify the upgraded version of APT repository %s" "$recipe"
            failed=true
            break
        fi
        repo_upgrades_applied=true
    done

    if $repo_upgrades_applied; then
        fancy_message info $"Refreshing APT indexes after repository upgrades"
        apt-get -o APT::Update::Error-Mode=any update || return 1
    fi
    ! $failed
}

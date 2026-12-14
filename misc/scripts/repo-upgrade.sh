#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function install_repo_upgrade() (
    local recipe="$1" catalog="$2"
    export PACKAGE="$recipe" REPO="$catalog" local=no type=install
    export URL="$catalog/packages/$recipe/$recipe.pacscript"
    unset CHILD PKGPATH
    repo.specify "$REPO"
    # shellcheck source=./misc/scripts/get-pacscript.sh
    source "$SCRIPTDIR/scripts/get-pacscript.sh" || return 1
    # shellcheck source=./misc/scripts/source-install.sh
    source "$SCRIPTDIR/scripts/source-install.sh" || return 1
    if recipe_uses_clean_build "$PACDIR/$recipe.pacscript"; then
        install_debian_source_recipe "$PACDIR/$recipe.pacscript" "$recipe" "$catalog" "$PWD"
    else
        run_host_recipe
    fi
)

function upgrade_repository_recipes() {
    local rows="$1" kind recipe binary planned candidate catalog architectures state installed failed=false
    while IFS=$'\t' read -r kind recipe binary planned candidate catalog architectures; do
        if [[ $kind == issue ]]; then
            fancy_message warn $"No compatible version of repository recipe %s was found for %s" "$recipe" "$CDISTRO"
            continue
        fi
        [[ $kind == repo ]] || continue
        repo_upgrades_available=true
        fancy_message info $"APT repository %s can be upgraded from %s to %s (%s)" \
            "$recipe" "$planned" "$candidate" "$catalog"
        [[ ${LIST_ONLY:-} ]] && continue
        ask $"Do you want to upgrade APT repository %s?" "$recipe" Y
        ((answer != 0)) || continue
        state="$(dpkg-query -W -f='${db:Status-Status}\t${Version}' "$binary" 2>/dev/null)" || state=''
        IFS=$'\t' read -r state installed <<< "$state"
        if [[ $state != installed || $installed != "$planned" ]]; then
            fancy_message error $"Installed version of %s changed during preparation" "$binary"
            failed=true
            break
        fi
        if ! verify_upgrade_candidate "$catalog" "$recipe" "$candidate" "$architectures"; then
            fancy_message error $"The update candidate for %s changed during preparation" "$recipe"
            failed=true
            break
        fi
        if ! install_repo_upgrade "$recipe" "$catalog"; then
            fancy_message error $"Could not upgrade APT repository %s" "$recipe"
            failed=true
            break
        fi
        state="$(dpkg-query -W -f='${db:Status-Status}\t${Version}' "$binary" 2>/dev/null)" || state=''
        IFS=$'\t' read -r state installed <<< "$state"
        if [[ $state != installed ]] ||
            [[ $candidate == *-debstall* && $installed =~ -pacstall[0-9]+$ ]] ||
            ! dpkg --compare-versions "$installed" ge "$candidate"; then
            fancy_message error $"Could not verify the upgraded version of APT repository %s" "$recipe"
            failed=true
            break
        fi
        repo_upgrades_applied=true
    done <<< "$rows"

    if $repo_upgrades_applied; then
        fancy_message info $"Refreshing APT indexes after repository upgrades"
        refresh_apt_indexes || return 1
    fi
    ! $failed
}

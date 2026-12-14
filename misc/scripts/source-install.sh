#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function recipe_backend() {
    local adapter="${SCRIPTDIR:-}/libdebstall/planning_adapter.py"
    if [[ ! -f $adapter ]]; then
        adapter="${BASH_SOURCE[0]%/*}/../../libdebstall/planning_adapter.py"
    fi
    python3 -IB "$adapter" "$@"
}

function recipe_install_plan() {
    recipe_backend install "$@"
}

function recipe_uses_clean_build() {
    [[ -r $1 && ${DEBSTALL_IN_CLEAN_BUILD:-} != 1 ]] || return 1
    local plan
    plan="$(recipe_install_plan "$1" "${1##*/}" '' '' install '' --)" || return 1
    [[ $plan == clean$'\t'* ]]
}

function install_debian_source_recipe() (
    local recipe="$1" base="$2" repo="$3" output="$4" catalog="$3"
    local builder work file arch artifact binary artifact_arch version installed choice status staged source_name record_origin=""
    local required_arches=",${5:-},"
    local expected_package="${6:-}" expected_version="${7:-}"
    local prepare_mode preparation route fingerprint selected_arches optional_arches foreign interaction migration=normal
    local architecture_action="build"
    local DISABLE_PROMPTS="${DISABLE_PROMPTS:-no}"
    local -a architectures artifacts verification=() foreign_arches=() requested_arches=()
    local -A versions=()
    builder="${SUDO_USER:-${DEBSTALL_USER:-}}"
    if [[ -z $builder || $builder == root ]]; then
        printf '%s\n' 'Run debstall as a regular user so the build can use a rootless chroot.' >&2
        return 1
    fi
    if ((DEBSTALL_INSTALL)) && ! grep -Eq '^ID="?debian"?$' /etc/os-release; then
        printf '%s\n' 'Install clean-build recipes on a Debian host, or use -B to export their packages.' >&2
        return 1
    fi
    [[ $base =~ ^[a-z0-9][a-z0-9.+-]*$ ]] || return 1
    work="$(mktemp -d /tmp/debstall-install.XXXXXXXX)" || return 1
    trap 'rm -rf -- "$work"' EXIT
    chmod 755 "$work" || return 1

    if [[ -n $repo ]]; then
        install -d "$work/recipe" || return 1
        cp -- "$recipe" "$work/recipe/$base.pacscript" || return 1
        repo="${repo%/}/packages/$base"
        status="$(curl -sSL -w '%{http_code}' -o "$work/files" -- "$repo/.debstall-files")" || return 1
        case "$status" in
            200) ;;
            404) : > "$work/files" ;; # Recipes without sidecar files need no manifest.
            *) printf 'Could not fetch recipe file list (HTTP %s): %s\n' "$status" "$repo/.debstall-files" >&2; return 1 ;;
        esac
        while IFS= read -r file || [[ -n $file ]]; do
            if [[ ! $file =~ ^([a-zA-Z0-9][a-zA-Z0-9.+~_-]*/)*[a-zA-Z0-9][a-zA-Z0-9.+~_-]*$ || $file == "$base.pacscript" ]]; then
                printf 'Invalid path in recipe file list: %s\n' "$file" >&2
                return 1
            fi
            mkdir -p -- "$(dirname -- "$work/recipe/$file")" || return 1
            curl -fsSL -o "$work/recipe/$file" -- "$repo/$file" || return 1
        done < "$work/files"
        recipe="$work/recipe/$base.pacscript"
    fi

    arch="$(dpkg --print-architecture)" || return 1
    prepare_mode=build
    if ((DEBSTALL_INSTALL)); then
        prepare_mode=install
        foreign="$(dpkg --print-foreign-architectures)" || return 1
        [[ -z $foreign ]] || mapfile -t foreign_arches <<< "$foreign"
    fi
    preparation="$(recipe_install_plan "$recipe" "$base" "$arch" "${CDISTRO:-}" "$prepare_mode" "$catalog" "${foreign_arches[@]}" --)" || return 1
    IFS=$'\t' read -r route fingerprint selected_arches optional_arches <<< "$preparation"
    if [[ $arch != i386 && $required_arches == *,i386,* ]]; then
        requested_arches+=(i386)
    elif [[ $DISABLE_PROMPTS != yes && $optional_arches == i386 && $required_arches == ,, ]]; then
        # Reuse the optional-dependency menu, with selection files scoped to this build.
        local PACDIR="$work/selection" pkgbase="$base"
        local -a choices=()
        fancy_message info $"Optional architectures"
        if ((DEBSTALL_INSTALL)); then
            architecture_action="build and install"
        fi
        printf '\t\t[0] Select none\n\t\t[1] i386: %s 32-bit packages\n' "$architecture_action"
        select_options $"Select optional architectures to build" 1 architectures || return 1
        read -ra choices < "${PACDIR}-selectopts-architectures-${pkgbase}" || return 1
        for choice in "${choices[@]}"; do
            if [[ $choice == 1 ]]; then
                requested_arches+=(i386)
                break
            fi
        done
    fi
    local updated_route updated_fingerprint
    preparation="$(recipe_install_plan "$recipe" "$base" "$arch" "${CDISTRO:-}" "$prepare_mode" "$catalog" "${foreign_arches[@]}" -- "${requested_arches[@]}")" || return 1
    IFS=$'\t' read -r updated_route updated_fingerprint selected_arches optional_arches <<< "$preparation"
    if [[ $updated_route != "$route" || $updated_fingerprint != "$fingerprint" ]]; then
        printf '%s\n' 'Recipe changed during preparation. Retry the operation.' >&2
        return 1
    fi
    IFS=, read -ra architectures <<< "$selected_arches"
    install -d -o "$builder" "$work/tmp" || return 1
    for arch in "${architectures[@]}"; do
        install -d -o "$builder" "$work/tmp/$arch" || return 1
    done
    recipe_backend build "${BASH_SOURCE[0]%/*}/clean-build.sh" "$work/tmp" \
        "$builder" "$fingerprint" "$work/artifacts" "$recipe" "$base" \
        "${architectures[0]}" "${CDISTRO:-}" "$prepare_mode" "$catalog" \
        "${foreign_arches[@]}" -- "${requested_arches[@]}" || return 1
    mapfile -t artifacts < "$work/artifacts"
    ((${#artifacts[@]})) || return 1

    if ((!DEBSTALL_INSTALL)); then
        for artifact in "${artifacts[@]}"; do
            [[ ! -e $output/${artifact##*/} && ! -L $output/${artifact##*/} ]] || {
                printf 'Output already exists: %s\n' "$output/${artifact##*/}" >&2
                return 1
            }
        done
        runuser -u "$builder" -- cp -- "${artifacts[@]}" "$output/" || return 1
        return 0
    fi

    local -a staged_artifacts=()
    install -d -m755 "$work/apt" || return 1
    for artifact in "${artifacts[@]}"; do
        source_name="${artifact##*/}"
        staged="$work/apt/$source_name"
        # Open the builder's file as the build user. APT receives a root-owned
        # snapshot that _apt can read and the build user cannot replace.
        runuser -u "$builder" -- cat -- "$artifact" > "$staged" || return 1
        chmod 0644 "$staged" || return 1
        staged_artifacts+=("$staged")
    done
    artifacts=("${staged_artifacts[@]}")
    for artifact in "${artifacts[@]}"; do
        binary="$(dpkg-deb -f "$artifact" Package)" || return 1
        version="$(dpkg-deb -f "$artifact" Version)" || return 1
        artifact_arch="$(dpkg-deb -f "$artifact" Architecture)" || return 1
        [[ $binary =~ ^[a-z0-9][a-z0-9+.-]*$ && $version =~ ^[0-9][a-zA-Z0-9:.+~_-]*$ &&
            $artifact_arch =~ ^[a-z0-9][a-z0-9-]*$ ]] || return 1
        verification+=("$binary:$artifact_arch=$version")
        if [[ ${versions[$binary]:-$version} != "$version" ]]; then
            printf 'Different versions of %s were built for co-installed architectures.\n' "$binary" >&2
            return 1
        fi
        versions["$binary"]="$version"
    done
    if [[ $expected_package && ${versions[$expected_package]:-} != "$expected_version" ]]; then
        printf 'The build did not produce %s at the planned version %s.\n' "$expected_package" "$expected_version" >&2
        return 1
    fi
    interaction=interactive
    [[ ${DISABLE_PROMPTS:-no} != yes ]] || interaction=automatic
    if [[ $base == *-repo && -f $METADIR/$base ]] &&
        ((${#versions[@]} == 1)) && [[ -n ${versions[$base]:-} ]]; then
        # shellcheck source=./misc/scripts/version-constraints.sh
        source "$SCRIPTDIR/scripts/version-constraints.sh" || return 1
        installed="$(dpkg-query -W -f='${Version}' "$base" 2>/dev/null)" || installed=''
        if repo_version_migration "$installed" "${versions[$base]}"; then
            migration=migrate
        fi
    fi
    recipe_backend apply-artifacts "$interaction" "$migration" "${artifacts[@]}" || return 1
    if [[ $catalog =~ ^(https?://|file:/)[-a-zA-Z0-9._:/~+%]+$ ]]; then
        record_origin="$catalog"
    fi
    recipe_backend record-group "$METADIR" clean "$base" "$record_origin" "${verification[@]}" || return 1
    recipe_backend publish-artifacts "${artifacts[@]}" || {
        printf '%s\n' 'Packages were installed. Publishing them to the local APT archive failed.' >&2
        return 1
    }
)

#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function recipe_uses_clean_build() {
    [[ -r $1 && ${DEBSTALL_IN_CLEAN_BUILD:-} != 1 ]] || return 1
    ! grep -Eq "^[[:blank:]]*clean_build=(false|\"false\"|'false')[[:blank:]]*(#.*)?$" "$1"
}

function recipe_allows_multiarch() {
    [[ -r $1 ]] || return 1
    ! grep -Eq "^[[:blank:]]*multiarch=(false|\"false\"|'false')[[:blank:]]*(#.*)?$" "$1"
}

function install_debian_source_recipe() (
    local client="$1" recipe="$2" base="$3" repo="$4" output="$5" catalog="$4"
    local builder work file arch artifact binary version installed preferences choice status
    local architecture_action="build"
    local DISABLE_PROMPTS="${DISABLE_PROMPTS:-no}"
    local -a architectures artifacts confirmation=()
    local -A filenames=() versions=()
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
    architectures=("$arch")
    # Exporting packages from a clean chroot does not require adding i386 to host APT.
    if [[ $DISABLE_PROMPTS != yes && $arch == amd64 ]] &&
        recipe_allows_multiarch "$recipe" &&
        { ((!DEBSTALL_INSTALL)) || dpkg --print-foreign-architectures | grep -Fxq i386; }; then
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
                architectures+=(i386)
                break
            fi
        done
    fi
    install -d -o "$builder" "$work/tmp" || return 1
    for arch in "${architectures[@]}"; do
        install -d -o "$builder" "$work/tmp/$arch" || return 1
        runuser -u "$builder" -- "$client" --clean-build --arch "$arch" \
            --output "$work/tmp/$arch" "$recipe" || return 1
    done
    shopt -s nullglob
    artifacts=()
    for arch in "${architectures[@]}"; do
        for artifact in "$work/tmp/$arch/"*.deb; do
            file="${artifact##*/}"
            if [[ ! ${filenames[$file]:-} ]]; then
                filenames["$file"]=1
                artifacts+=("$artifact")
            fi
        done
    done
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

    for artifact in "${artifacts[@]}"; do
        binary="$(dpkg-deb -f "$artifact" Package)" || return 1
        version="$(dpkg-deb -f "$artifact" Version)" || return 1
        [[ $binary =~ ^[a-z0-9][a-z0-9+.-]*$ && $version =~ ^[0-9][a-zA-Z0-9:.+~_-]*$ ]] || return 1
        if [[ ${versions[$binary]:-$version} != "$version" ]]; then
            printf 'Different versions of %s were built for co-installed architectures.\n' "$binary" >&2
            return 1
        fi
        versions["$binary"]="$version"
    done
    # The build may have inherited a private umask. APT reads these files as _apt.
    runuser -u "$builder" -- chmod 0644 -- "${artifacts[@]}" || return 1
    [[ ${DISABLE_PROMPTS:-no} != yes ]] || confirmation=(-y)
    if [[ $base == *-repo && -f $METADIR/$base ]] &&
        ((${#versions[@]} == 1)) && [[ -n ${versions[$base]:-} ]]; then
        # shellcheck source=./misc/scripts/version-constraints.sh
        source "$SCRIPTDIR/scripts/version-constraints.sh" || return 1
        installed="$(dpkg-query -W -f='${Version}' "$base" 2>/dev/null)" || installed=''
        if repo_version_migration "$installed" "${versions[$base]}"; then
            confirmation+=(--allow-downgrades)
        fi
    fi
    apt-get "${confirmation[@]}" --no-remove --reinstall install "${artifacts[@]}" || return 1
    install -d "$METADIR" || return 1
    for binary in "${!versions[@]}"; do
        version="${versions[$binary]}"
        installed="$(dpkg-query -W -f='${db:Status-Status}\t${Version}\n' "$binary:*")" || return 1
        if ! grep -Fxq $'installed\t'"$version" <<< "$installed"; then
            printf 'Could not confirm installation of %s=%s\n' "$binary" "$version" >&2
            return 1
        fi
        preferences="$(mktemp "$METADIR/.debstall.XXXXXXXX")" || return 1
        printf '_name="%s"\n_pkgbase="%s"\n_gives="%s"\n_version="%s"\n_debian_source_group="true"\n' \
            "$binary" "$base" "$binary" "$version" > "$preferences" || return 1
        if [[ $base == *-repo && $catalog =~ ^(https?://|file:/)[-a-zA-Z0-9._:/~+%]+$ ]]; then
            printf '_remoterepo="%s"\n' "${catalog%/}" >> "$preferences" || return 1
        fi
        chmod 644 "$preferences" && mv -fT -- "$preferences" "$METADIR/$binary" || return 1
    done
)

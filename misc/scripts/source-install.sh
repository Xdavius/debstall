#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function install_debian_source_recipe() (
    local client="$1" recipe="$2" base="$3" repo="$4" output="$5"
    local builder work file arch artifact binary version installed preferences
    local -a architectures artifacts confirmation=()
    local -A filenames=() versions=()
    builder="${SUDO_USER:-${PACSTALL_USER:-}}"
    if [[ -z $builder || $builder == root ]]; then
        printf '%s\n' 'Run debstall as a regular user so the build can use a rootless chroot.' >&2
        return 1
    fi
    if ((PACSTALL_INSTALL)) && ! grep -Eq '^ID="?debian"?$' /etc/os-release; then
        printf '%s\n' 'Install Debian source recipes on a Debian host, or use -B to export their packages.' >&2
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
        curl -fsSL -o "$work/files" -- "$repo/.debstall-files" || return 1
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
    if [[ $arch == amd64 ]] && dpkg --print-foreign-architectures | grep -Fxq i386; then
        architectures+=(i386)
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

    if ((!PACSTALL_INSTALL)); then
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
    [[ ${DISABLE_PROMPTS:-no} != yes ]] || confirmation=(-y)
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
        chmod 644 "$preferences" && mv -fT -- "$preferences" "$METADIR/$binary" || return 1
    done
)

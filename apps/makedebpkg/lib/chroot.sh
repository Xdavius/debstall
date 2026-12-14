#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
export HOME=/root LOGNAME=root USER=root
export PATH=/usr/sbin:/usr/bin:/sbin:/bin LC_ALL=C.UTF-8 DEBIAN_FRONTEND=noninteractive

# The chroot inherits the hostname but has its own hosts file.
build_hostname="$(uname -n)"
if [[ $build_hostname =~ ^[a-zA-Z0-9][a-zA-Z0-9.-]*$ ]] &&
    ! getent -s files hosts "$build_hostname" >/dev/null; then
    printf '127.0.1.1 %s\n' "$build_hostname" >> /etc/hosts
fi

[[ $(dpkg --print-architecture) == "$1" ]]
target_arch=$1
target_suite=$5
runtime_output=/tmp/debstall-runtime
runtime_base_sources=/tmp/debstall-base-sources
backports_sources=/etc/apt/sources.list.d/debstall-build-backports.list

get_binaries() {
    shopt -s nullglob
    packages=(./*.deb)
    ((${#packages[@]})) || { printf '%s\n' 'No binary package was produced' >&2; return 1; }
    for package in "${packages[@]}"; do
        [[ -f $package && ! -L $package ]] || return 1
        architecture="$(dpkg-deb -f "$package" Architecture)"
        [[ $architecture == "$target_arch" || $architecture == all ]] || {
            printf 'Wrong architecture for %s: %s (expected %s or all)\n' "$package" "$architecture" "$target_arch" >&2
            return 1
        }
    done
}

check_debian_runtime() {
    local base_plan
    local -a simulation=(--simulate -o Dir::State::status=/tmp/debstall-apt-status --no-remove install "$@")

    if base_plan="$(apt-get -o "Dir::Etc::sourceparts=$runtime_base_sources" "${simulation[@]}" 2>&1)"; then
        printf '%s\n' "$base_plan"
        return 0
    fi

    if [[ -s $backports_sources ]] && apt-get -t "$VERSION_CODENAME-backports" "${simulation[@]}"; then
        printf 'Warning: the runtime installation simulation for %s on Debian %s requires %s-backports.\n' \
            "$target_arch" "$VERSION_CODENAME" "$VERSION_CODENAME" >&2
        printf 'APT result without backports:\n%s\n' "$base_plan" >&2
        return 0
    fi

    printf 'APT result without backports:\n%s\n' "$base_plan" >&2
    return 1
}

write_debian_srcinfo() (
    set +u
    local changelog="$1" destination="$2" scripts=/tmp/debstall-input/scripts
    debian_source_package="$(dpkg-parsechangelog -l "$changelog" -S Source)" || exit 1
    debian_version="$(dpkg-parsechangelog -l "$changelog" -S Version)" || exit 1
    dpkg --validate-version "$debian_version" || exit 1
    source "$scripts/report.sh" || exit 1
    source "$scripts/runtime.sh" || exit 1
    def_colors
    decl_scriptvars
    source "$scripts/srcinfo.sh" || exit 1
    install -d "$destination"
    srcinfo.print_out > "$destination/.SRCINFO"
)

build_debian_recipe() (
    recipe_file=$1
    destination=$2
    build_action=$3
    shift 3
    for ancestor in "$@"; do
        if [[ $recipe_file == "$ancestor" ]]; then
            printf 'Circular build dependency: %s\n' "${recipe_file#/tmp/debstall-input/recipe/}" >&2
            exit 1
        fi
    done
    # This mode is explicit and reads only the trusted local recipe in the chroot.
    recipe_dir="${recipe_file%/*}"
    compatible=()
    debian_source_patches=()
    pacbuilddeps=()
    pacdeps=()
    debian_runtime=()
    apt_options=()
    unset debian_source debian_backports
    # shellcheck disable=SC1090
    source "$recipe_file"
    if [[ ! ${debian_source:-} =~ ^[a-zA-Z0-9][a-zA-Z0-9.+~_-]*\.dsc$ ||
          ! -f $recipe_dir/$debian_source ]]; then
        printf '%s\n' 'Set debian_source to a .dsc filename next to the recipe.' >&2
        exit 1
    fi
    # shellcheck disable=SC1091
    source /etc/os-release
    if ((${#compatible[@]})); then
        compatible_release=false
        for release in "${compatible[@]}"; do
            case "$release" in
                "$ID:$VERSION_CODENAME"|"$ID:${VERSION_ID:-}"|"$ID:*"|"*:$VERSION_CODENAME"|"*:${VERSION_ID:-}")
                    compatible_release=true
                    break
                    ;;
            esac
        done
        if ! $compatible_release; then
            printf 'This recipe targets %s. The %s chroot is %s:%s.\n' "${compatible[*]}" "$target_suite" "$ID" "$VERSION_CODENAME" >&2
            exit 1
        fi
    fi

    if [[ $build_action != metadata && ${debian_backports:-false} == true ]]; then
        backports="$VERSION_CODENAME-backports"
        printf 'deb https://deb.debian.org/debian %s main\n' "$backports" \
            > "$backports_sources"
        apt-get -o APT::Update::Error-Mode=any update
        apt_options=(-t "$backports")
    fi

    build_dir="$(mktemp -d /tmp/debstall-source.XXXXXXXX)"
    chmod 755 "$build_dir"
    chown nobody "$build_dir"
    cd "$build_dir"
    cp -- "$recipe_dir/$debian_source" .
    package_name="$(awk '$1 == "Source:" {print $2; exit}' "$debian_source")"
    [[ $package_name =~ ^[a-z0-9][a-z0-9.+-]+$ ]] || { printf 'Invalid Source field in %s\n' "$debian_source" >&2; exit 1; }
    pool_prefix="${package_name:0:1}"
    if [[ $package_name == lib* ]]; then pool_prefix="${package_name:0:4}"; fi
    pool="https://deb.debian.org/debian/pool/main/$pool_prefix/$package_name"
    awk '/^Checksums-Sha256:/{checksums=1; next} /^[^ ]/{checksums=0} checksums && NF' "$debian_source" > checksums
    [[ -s checksums ]] || { printf 'Missing SHA256 checksums in %s\n' "$debian_source" >&2; exit 1; }
    while read -r sha256 size file; do
        if [[ ! $sha256 =~ ^[a-f0-9]{64}$ || ! $size =~ ^[0-9]+$ ||
              ! $file =~ ^[a-zA-Z0-9][a-zA-Z0-9.+~_-]*$ || $file == "$debian_source" || $file == checksums ]]; then
            printf 'Invalid SHA256 entry in %s\n' "$debian_source" >&2
            exit 1
        fi
        if [[ -f $recipe_dir/$file ]]; then
            cp -- "$recipe_dir/$file" "$file"
        elif ! curl -fsSL --retry 2 -o "$file" "$pool/$file"; then
            sha1="$(awk -v file="$file" '/^Checksums-Sha1:/{checksums=1; next} /^[^ ]/{checksums=0} checksums && $3 == file {print $1; exit}' "$debian_source")"
            [[ $sha1 =~ ^[a-f0-9]{40}$ ]] || { printf 'No snapshot hash available for %s\n' "$file" >&2; exit 1; }
            curl -fsSL --retry 2 -o "$file" "https://snapshot.debian.org/file/$sha1"
        fi
        printf '%s  %s\n' "$sha256" "$file" | sha256sum --check
    done < checksums
    runuser -u nobody -- env HOME="$PWD" dpkg-source -x "$debian_source" source
    for patch_file in "${debian_source_patches[@]}"; do
        patch_path="$(realpath -e -- "$recipe_dir/$patch_file")"
        if [[ $patch_path != "$recipe_dir/"* || ! -f $patch_path ]]; then
            printf 'Patch must be a file inside the recipe directory: %s\n' "$patch_file" >&2
            exit 1
        fi
        runuser -u nobody -- patch --directory=source --strip=1 --batch --forward --fuzz=0 < "$patch_path"
    done
    if [[ $build_action == metadata ]]; then
        write_debian_srcinfo source/debian/changelog "$destination"
        exit
    fi
    if [[ $destination == /tmp/debstall-output ]]; then
        if [[ -d /tmp/debstall-input/build-deps ]]; then
            apt-get "${apt_options[@]}" -y --no-install-recommends install /tmp/debstall-input/build-deps/*.deb
        fi
        # Runtime validation excludes dependencies installed only for the build.
        cp /var/lib/dpkg/status /tmp/debstall-apt-status
    fi
    for kind in pacdeps pacbuilddeps; do
      declare -n dependencies="$kind"
      for dependency in "${dependencies[@]}"; do
        dependency_path="$(realpath -e -- "$recipe_dir/$dependency")" || {
            printf 'Build dependency recipe not found: %s\n' "$dependency" >&2
            exit 1
        }
        if [[ $dependency_path != /tmp/debstall-input/recipe/*.pacscript || ! -f $dependency_path ]]; then
            printf 'Build dependency must be a pacscript inside the local recipe tree: %s\n' "$dependency" >&2
            exit 1
        fi
        dependency_output="$(mktemp -d /tmp/debstall-builddep.XXXXXXXX)"
        chmod 755 "$dependency_output"
        printf 'Building %s prerequisite %s for %s\n' "$kind" "$dependency" "$target_arch"
        if [[ $kind == pacdeps ]]; then
            build_debian_recipe "$dependency_path" "$dependency_output" build "$@" "$recipe_file"
        else
            (runtime_output=''; build_debian_recipe "$dependency_path" "$dependency_output" build "$@" "$recipe_file")
        fi
        apt-get "${apt_options[@]}" -y --no-install-recommends install "$dependency_output/"*.deb
      done
      unset -n dependencies
    done
    printf 'Checking %s for %s in %s (%s)\n' "$debian_source" "$target_arch" "$target_suite" "$VERSION_CODENAME"
    apt-get "${apt_options[@]}" --simulate build-dep ./source
    if [[ $build_action == check ]]; then exit 0; fi

    apt-get "${apt_options[@]}" -y build-dep ./source
    (cd source && runuser -u nobody -- env HOME="$PWD" dpkg-buildpackage -b -us -uc)
    get_binaries
    runtime_packages=()
    if [[ -n $runtime_output ]]; then
        if ((${#debian_runtime[@]})); then
            for binary in "${debian_runtime[@]}"; do
                matches=("$binary"_*.deb)
                if ((${#matches[@]} != 1)); then
                    printf 'Expected one binary package for %s from %s\n' "$binary" "$debian_source" >&2
                    exit 1
                fi
                runtime_packages+=("${matches[0]}")
            done
        else
            runtime_packages=("${packages[@]}")
        fi
    fi
    install -d "$destination"
    if [[ $destination == /tmp/debstall-output ]]; then
        runtime_dependencies=("$runtime_output/"*.deb)
        check_debian_runtime "${runtime_packages[@]/#/.\/}" "${runtime_dependencies[@]}"
        cp -- "${runtime_packages[@]}" "${runtime_dependencies[@]}" "$destination/"
    else
        if [[ -n $runtime_output ]]; then
            install -d "$runtime_output"
            cp -- "${runtime_packages[@]}" "$runtime_output/"
        fi
        mv -- "${packages[@]}" "$destination/"
    fi
)

if [[ $3 == debian-source ]]; then
    # Keep the original suite sources for the runtime check, including when a
    # nested recipe enables backports later.
    install -d "$runtime_base_sources"
    if [[ -d /etc/apt/sources.list.d ]]; then
        cp -a /etc/apt/sources.list.d/. "$runtime_base_sources/"
    fi
    build_debian_recipe "/tmp/debstall-input/recipe/$2" /tmp/debstall-output "$4"
else
    # The SPDX data package is missing from some Debian suites (including trixie).
    if apt-cache show spdx-licenses >/dev/null 2>&1; then
        apt-get install -y --no-install-recommends spdx-licenses
    else
        curl -fsSL 'https://deb.debian.org/debian/pool/main/s/spdx-licenses/spdx-licenses_3.27.0+ds-1_all.deb' -o /tmp/spdx-licenses.deb
        printf '%s  %s\n' 'e6693968d990377cd8ed2cda870937e9f952ee7c56e4f577c9c8ad6ba5914548' /tmp/spdx-licenses.deb | sha256sum --check
        dpkg -i /tmp/spdx-licenses.deb
    fi
    install -Dm755 /tmp/debstall-input/recipe-worker.sh /usr/share/makedebpkg/recipe-worker.sh
    install -Dm755 -t /usr/share/makedebpkg/scripts /tmp/debstall-input/scripts/*.sh
    install -d /tmp/debstall-output
    cd /tmp/debstall-output
    cp /var/lib/dpkg/status /tmp/debstall-apt-status
    read -r source_base < /tmp/debstall-input/source-base
    DEBSTALL_IN_CLEAN_BUILD=1 bash /usr/share/makedebpkg/recipe-worker.sh /usr/share/makedebpkg \
        /tmp/makedebpkg build "/tmp/debstall-input/recipe/$2" '' '' '' "$source_base" </dev/null
    mv /tmp/makedebpkg/output/*.deb .
    get_binaries
    apt-get -s -o Dir::State::status=/tmp/debstall-apt-status install "${packages[@]}"
fi

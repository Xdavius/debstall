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


if [[ $3 == debian-source ]]; then
    source /tmp/debstall-input/debian-source.sh
    source /tmp/debstall-input/git-source.sh
    source /tmp/debstall-input/dkms.sh
    source /tmp/debstall-input/cargo.sh
    # Keep the original suite sources for the runtime check, including when a
    # nested recipe enables backports later.
    install -d "$runtime_base_sources"
    if [[ -d /etc/apt/sources.list.d ]]; then
        cp -a "${DEBSTALL_RUNTIME_SOURCES:-/etc/apt/sources.list.d}/." "$runtime_base_sources/"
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
    cp "${DEBSTALL_RUNTIME_STATUS:-/var/lib/dpkg/status}" /tmp/debstall-apt-status
    read -r source_base < /tmp/debstall-input/source-base
    DEBSTALL_IN_CLEAN_BUILD=1 bash /usr/share/makedebpkg/recipe-worker.sh /usr/share/makedebpkg \
        /tmp/makedebpkg build "/tmp/debstall-input/recipe/$2" '' '' '' "$source_base" </dev/null
    mv /tmp/makedebpkg/output/*.deb .
    get_binaries
    apt-get -s -o Dir::State::status=/tmp/debstall-apt-status install "${packages[@]}"
fi

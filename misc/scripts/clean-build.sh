#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

set -euo pipefail

usage() {
    printf '%s\n' 'Usage: debstall --clean-build --suite SUITE --arch ARCH [--output DIRECTORY] RECIPE.pacscript' \
        'Build a trusted local pacscript in a fresh Debian chroot. Requires mmdebstrap, uidmap, arch-test, Debian archive keys and unprivileged user namespaces.' \
        'Supported architectures: amd64, i386. The recipe and its sibling files are copied into the chroot.' \
        'Use --debian-source to build an exact Debian source version from the recipe.' \
        'Use --debian-source --check to resolve build dependencies without compiling.'
}

fail() {
    printf 'clean-build: %s\n' "$*" >&2
    exit 1
}

client="$1"
shift
suite=''
arch=''
output="$PWD"
recipe=''
mode=pacscript
check=false
while (($#)); do
    case "$1" in
        --suite|--arch|--output)
            (($# >= 2)) && [[ -n $2 && $2 != -* ]] || fail "Missing value for $1"
            case "$1" in
                --suite) suite="$2" ;;
                --arch) arch="$2" ;;
                --output) output="$2" ;;
            esac
            shift 2
            ;;
        --debian-source) mode=debian-source; shift ;;
        --check) check=true; shift ;;
        -h|--help) usage; exit 0 ;;
        -*) fail "Unknown option: $1" ;;
        *)
            [[ -z $recipe ]] || fail 'Specify exactly one local pacscript'
            recipe="$1"
            shift
            ;;
    esac
done
[[ $suite =~ ^[a-z][a-z0-9-]*$ ]] || fail 'Specify a Debian suite such as trixie'
if $check && [[ $mode != debian-source ]]; then
    fail '--check requires --debian-source'
fi
case "$arch" in amd64|i386) ;; *) fail 'Specify --arch amd64 or --arch i386' ;; esac
[[ $(uname -m) == x86_64 ]] || fail 'amd64 and i386 clean builds currently require an x86-64 kernel'
[[ -f $recipe ]] || fail 'Specify a readable local .pacscript'
recipe="$(realpath -- "$recipe")"
name="${recipe##*/}"
[[ $name =~ ^[a-z0-9][a-z0-9.+-]*\.pacscript$ ]] || fail 'The recipe filename must be a Pacstall package name ending in .pacscript'
((EUID != 0)) || fail 'Run as a regular user without sudo'
[[ -r /etc/ssl/certs/ca-certificates.crt ]] || fail 'Install ca-certificates on your build machine'
command -v mmdebstrap >/dev/null || fail 'Install mmdebstrap, uidmap and arch-test on your Debian build machine'

if ! $check; then mkdir -p -- "$output"; fi
output="$(realpath -m -- "$output")"
work="$(mktemp -d /tmp/debstall-build.XXXXXXXX)"
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/debstall-input/recipe" "$work/debstall-input/scripts"
scripts="$(dirname -- "${BASH_SOURCE[0]}")"
cp -- "$client" "$work/debstall-input/debstall"
cp -- "$scripts/"*.sh "$work/debstall-input/scripts/"
# Copy the recipe before the build. Do not mount the checkout into the chroot.
# Exclude VCS data and the destination if it is under the recipe directory.
for entry in "${recipe%/*}/"* "${recipe%/*}/".[!.]* "${recipe%/*}/"..?*; do
    [[ -e $entry || -L $entry ]] || continue
    [[ ${entry##*/} != .git ]] || continue
    if [[ -d $entry && ! -L $entry ]]; then
        entry_path="$(realpath -- "$entry")"
        if [[ $output/ == "$entry_path/"* || $work/ == "$entry_path/"* ]]; then continue; fi
    fi
    cp -a -- "$entry" "$work/debstall-input/recipe/"
done
cat > "$work/debstall-input/run" <<'RUN'
#!/bin/bash
set -euo pipefail
export HOME=/root LOGNAME=root USER=root
export PATH=/usr/sbin:/usr/bin:/sbin:/bin LC_ALL=C.UTF-8 DEBIAN_FRONTEND=noninteractive

[[ $(dpkg --print-architecture) == "$1" ]]
if [[ $3 == debian-source ]]; then
    # This mode is explicit and reads only the trusted local recipe in the chroot.
    # shellcheck disable=SC1090
    source "/tmp/debstall-input/recipe/$2"
    if [[ ! ${debian_source:-} =~ ^[a-z0-9][a-z0-9.+-]+=[a-zA-Z0-9.+:~-]+$ ||
          ! ${debian_source_suite:-} =~ ^[a-z][a-z0-9-]*$ ]]; then
        printf '%s\n' 'Set debian_source=package=version and debian_source_suite in the recipe.' >&2
        exit 1
    fi
    # Add a source index only. Binary dependencies come from the target suite.
    printf 'deb-src https://deb.debian.org/debian %s main\n' "$debian_source_suite" \
        > /etc/apt/sources.list.d/debstall-build-source.list
    apt-get -o APT::Update::Error-Mode=any update
    printf 'Checking %s from %s for %s in %s\n' "$debian_source" "$debian_source_suite" "$1" "$5"
    apt-get --simulate --only-source build-dep "$debian_source"
    if [[ $4 == true ]]; then exit 0; fi

    cp /var/lib/dpkg/status /tmp/debstall-apt-status
    apt-get -y --only-source build-dep "$debian_source"
    install -d -o nobody /tmp/debstall-source
    cd /tmp/debstall-source
    runuser -u nobody -- env HOME="$PWD" bash -eu -c '
        apt-get --download-only --only-source source "$1"
        dpkg-source -x ./*.dsc source
        cd source
        dpkg-buildpackage -b -us -uc
    ' bash "$debian_source"
    install -d /tmp/debstall-output
    mv -- ./*.deb /tmp/debstall-output/
    cd /tmp/debstall-output
else
    # The SPDX data package is missing from some Debian suites (including trixie).
    if apt-cache show spdx-licenses >/dev/null 2>&1; then
        apt-get install -y --no-install-recommends spdx-licenses
    else
        curl -fsSL 'https://deb.debian.org/debian/pool/main/s/spdx-licenses/spdx-licenses_3.27.0+ds-1_all.deb' -o /tmp/spdx-licenses.deb
        printf '%s  %s\n' 'e6693968d990377cd8ed2cda870937e9f952ee7c56e4f577c9c8ad6ba5914548' /tmp/spdx-licenses.deb | sha256sum --check
        dpkg -i /tmp/spdx-licenses.deb
    fi
    install -Dm755 /tmp/debstall-input/debstall /usr/bin/debstall
    install -Dm755 -t /usr/share/pacstall/scripts /tmp/debstall-input/scripts/*.sh
    install -d /usr/share/pacstall/repo /usr/src/pacstall /var/lib/pacstall/metadata /var/log/pacstall/error_log /tmp/debstall-output
    printf '%s\n' 'https://raw.githubusercontent.com/pacstall/pacstall-programs/master' > /usr/share/pacstall/repo/pacstallrepo
    cd /tmp/debstall-output
    cp /var/lib/dpkg/status /tmp/debstall-apt-status
    # The entire client already runs in the isolated rootfs.
    debstall -P -B -Ns -I "/tmp/debstall-input/recipe/$2" </dev/null
fi
shopt -s nullglob
packages=(./*.deb)
((${#packages[@]})) || { printf '%s\n' 'No binary package was produced' >&2; exit 1; }
for package in "${packages[@]}"; do
    [[ -f $package && ! -L $package ]] || exit 1
    architecture="$(dpkg-deb -f "$package" Architecture)"
    [[ $architecture == "$1" || $architecture == all ]] || {
        printf 'Wrong architecture for %s: %s (expected %s or all)\n' "$package" "$architecture" "$1" >&2
        exit 1
    }
done
apt-get -s -o Dir::State::status=/tmp/debstall-apt-status install "${packages[@]}"
RUN

deps='sudo,wget,unzip,git,zstd,iputils-ping,aptitude,jq,distro-info-data,gettext,curl,ca-certificates,procps'
if [[ $mode == debian-source ]]; then
    deps='ca-certificates,dpkg-dev'
fi
runner=/bin/bash
if [[ $arch == i386 ]]; then runner='/usr/bin/linux32 /bin/bash'; fi
export_hook=()
if ! $check; then
    export_hook=("--customize-hook=copy-out /tmp/debstall-output $work")
fi
mmdebstrap --mode=unshare --variant=buildd --architectures="$arch" --include="$deps" \
    --keyring=/usr/share/keyrings/debian-archive-keyring.gpg \
    --essential-hook="mkdir -p \"\$1/etc/ssl/certs\"" \
    --essential-hook='upload /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt' \
    --customize-hook="copy-in $work/debstall-input /tmp" \
    --customize-hook="chroot \"\$1\" /usr/bin/env -i $runner /tmp/debstall-input/run $arch $name $mode $check $suite" \
    "${export_hook[@]}" \
    "$suite" /dev/null 'https://deb.debian.org/debian'

if $check; then exit 0; fi
shopt -s nullglob
packages=("$work/debstall-output/"*.deb)
((${#packages[@]})) || fail 'No packages were exported from the build'
for package in "${packages[@]}"; do
    [[ -f $package && ! -L $package ]] || fail "Invalid artifact: ${package##*/}"
    [[ ! -e $output/${package##*/} && ! -L $output/${package##*/} ]] || fail "Output already exists: $output/${package##*/}"
done
for package in "${packages[@]}"; do
    destination="$output/${package##*/}"
    (set -o noclobber; cat -- "$package" > "$destination")
    printf 'Built %s\n' "$destination"
done

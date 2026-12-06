#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

set -euo pipefail

usage() {
    printf '%s\n' 'Usage: debstall --clean-build --suite SUITE --arch ARCH [--output DIRECTORY] RECIPE.pacscript' \
        'Build a trusted local pacscript in a fresh Debian chroot. Requires mmdebstrap, uidmap, arch-test, Debian archive keys and unprivileged user namespaces.' \
        'Supported architectures: amd64, i386. The recipe and its sibling files are copied into the chroot.'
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
case "$arch" in amd64|i386) ;; *) fail 'Specify --arch amd64 or --arch i386' ;; esac
[[ $(uname -m) == x86_64 ]] || fail 'amd64 and i386 clean builds currently require an x86-64 kernel'
[[ -f $recipe ]] || fail 'Specify a readable local .pacscript'
recipe="$(realpath -- "$recipe")"
name="${recipe##*/}"
[[ $name =~ ^[a-z0-9][a-z0-9.+-]*\.pacscript$ ]] || fail 'The recipe filename must be a Pacstall package name ending in .pacscript'
((EUID != 0)) || fail 'Run as a regular user without sudo'
[[ -r /etc/ssl/certs/ca-certificates.crt ]] || fail 'Install ca-certificates on your build machine'
command -v mmdebstrap >/dev/null || fail 'Install mmdebstrap, uidmap and arch-test on your Debian build machine'

mkdir -p -- "$output"
output="$(realpath -- "$output")"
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
runner=/bin/bash
if [[ $arch == i386 ]]; then runner='/usr/bin/linux32 /bin/bash'; fi
mmdebstrap --mode=unshare --variant=buildd --architectures="$arch" --include="$deps" \
    --keyring=/usr/share/keyrings/debian-archive-keyring.gpg \
    --essential-hook="mkdir -p \"\$1/etc/ssl/certs\"" \
    --essential-hook='upload /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt' \
    --customize-hook="copy-in $work/debstall-input /tmp" \
    --customize-hook="chroot \"\$1\" /usr/bin/env -i $runner /tmp/debstall-input/run $arch $name" \
    --customize-hook="copy-out /tmp/debstall-output $work" \
    "$suite" /dev/null 'https://deb.debian.org/debian'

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

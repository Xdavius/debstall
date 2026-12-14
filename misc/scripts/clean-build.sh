#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

set -euo pipefail

usage() {
    printf '%s\n' 'Usage: debstall --clean-build [--suite SUITE] [--arch ARCH] [--output DIRECTORY] RECIPE.pacscript' \
        'Build a trusted local pacscript in a fresh Debian chroot. Requires mmdebstrap, uidmap, arch-test, Debian archive keys and unprivileged user namespaces.' \
        'Supported architectures: amd64, i386. The recipe and its sibling files are copied into the chroot.' \
        'Recipes declaring debian_source automatically build the specified local .dsc.' \
        'Use --with-debs DIRECTORY to install local build prerequisites inside that chroot.' \
        'Use --check on a Debian source recipe to resolve build dependencies without compiling it.'
}

fail() {
    printf 'clean-build: %s\n' "$*" >&2
    exit 1
}

suite=''
arch=''
output="$PWD"
recipe=''
mode=pacscript
check=false
build_deps=''
while (($#)); do
    case "$1" in
        --suite|--arch|--output|--with-debs)
            (($# >= 2)) && [[ -n $2 && $2 != -* ]] || fail "Missing value for $1"
            case "$1" in
                --suite) suite="$2" ;;
                --arch) arch="$2" ;;
                --output) output="$2" ;;
                --with-debs) build_deps="$2" ;;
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
[[ -f $recipe ]] || fail 'Specify a readable local .pacscript'
recipe="$(realpath -- "$recipe")"
name="${recipe##*/}"
[[ $name =~ ^[a-z0-9][a-z0-9.+-]*\.pacscript$ ]] || fail 'The recipe filename must be a package name ending in .pacscript'
if grep -Eq '^[[:blank:]]*debian_source=' "$recipe"; then mode=debian-source; fi
if [[ -z $suite ]]; then
    suite="$(awk -F= '$1 == "ID" {id=$2} $1 == "VERSION_CODENAME" {codename=$2}
        END {gsub(/"/, "", id); gsub(/"/, "", codename); print (id == "debian" && codename != "" ? codename : "trixie")}' /etc/os-release)"
fi
[[ $suite =~ ^[a-z][a-z0-9-]*$ ]] || fail 'Specify a Debian suite such as trixie'
if $check && [[ $mode != debian-source ]]; then
    fail '--check requires a recipe declaring debian_source'
fi
if [[ -n $build_deps ]]; then
    [[ $mode == debian-source ]] || fail '--with-debs requires a recipe declaring debian_source'
    [[ -d $build_deps ]] || fail '--with-debs requires a directory of local .deb files'
    build_deps="$(realpath -- "$build_deps")"
fi
if [[ -z $arch ]]; then
    if command -v dpkg >/dev/null; then arch="$(dpkg --print-architecture)"; else arch=amd64; fi
fi
case "$arch" in amd64|i386) ;; *) fail 'Specify --arch amd64 or --arch i386' ;; esac
[[ $(uname -m) == x86_64 ]] || fail 'amd64 and i386 clean builds currently require an x86-64 kernel'
((EUID != 0)) || fail 'Run as a regular user without sudo'
[[ -r /etc/ssl/certs/ca-certificates.crt ]] || fail 'Install ca-certificates on your build machine'
command -v mmdebstrap >/dev/null || fail 'Install mmdebstrap, uidmap and arch-test on your Debian build machine'

recipe_tmp=/tmp
if grep -Eq "^[[:blank:]]*clean_build_on_disk[[:blank:]]*=[[:blank:]]*(true|\"true\"|'true')[[:blank:]]*(#.*)?$" "$recipe"; then
    recipe_tmp=/var/tmp
fi
chroot_tmp="${DEBSTALL_TMPDIR:-${TMPDIR:-$recipe_tmp}}"
[[ -d $chroot_tmp && -w $chroot_tmp && -x $chroot_tmp ]] || fail "Chroot temporary directory is not writable: $chroot_tmp"
chroot_tmp="$(realpath -e -- "$chroot_tmp")"

if ! $check; then mkdir -p -- "$output"; fi
output="$(realpath -m -- "$output")"
work="$(mktemp -d -- "$chroot_tmp/debstall-build.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/debstall-input/recipe" "$work/debstall-input/scripts"
scripts="$(dirname -- "${BASH_SOURCE[0]}")"
cp -- "$scripts/"*.sh "$work/debstall-input/scripts/"
engine_data="$scripts/.."
if [[ ! -d $engine_data/libdebstall ]]; then
    engine_data="$scripts/../.."
fi
install -Dm644 -t "$work/debstall-input/libdebstall" "$engine_data/libdebstall/"*.py
if [[ -n $build_deps ]]; then
    mkdir -p "$work/debstall-input/build-deps"
    for package in "$build_deps/"*.deb; do
        [[ -f $package && ! -L $package ]] || fail "No regular .deb file at $package"
        cp -- "$package" "$work/debstall-input/build-deps/"
    done
fi
# Copy the recipe before the build. Do not mount the checkout into the chroot.
# Exclude VCS data and the destination if it is under the recipe directory.
for entry in "${recipe%/*}/"* "${recipe%/*}/".[!.]* "${recipe%/*}/"..?*; do
    [[ -e $entry || -L $entry ]] || continue
    [[ ${entry##*/} != .git ]] || continue
    if [[ -d $entry && ! -L $entry ]]; then
        entry_path="$(realpath -- "$entry")"
        if [[ $output/ == "$entry_path/"* || $work/ == "$entry_path/"* || $build_deps/ == "$entry_path/"* ]]; then continue; fi
    fi
    cp -a -- "$entry" "$work/debstall-input/recipe/"
done
cat > "$work/debstall-input/run" <<'RUN'
#!/bin/bash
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

apt_driver() {
    /usr/bin/python3 -IB /usr/share/debstall/libdebstall/apt_driver.py "$@"
}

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
    local -a simulation=(--simulate --status /tmp/debstall-apt-status --no-remove install "$@")

    if base_plan="$(apt_driver --sourceparts "$runtime_base_sources" "${simulation[@]}" 2>&1)"; then
        printf '%s\n' "$base_plan"
        return 0
    fi

    if [[ -s $backports_sources ]] && apt_driver --release "$VERSION_CODENAME-backports" "${simulation[@]}"; then
        printf 'Warning: the runtime installation simulation for %s on Debian %s requires %s-backports.\n' \
            "$target_arch" "$VERSION_CODENAME" "$VERSION_CODENAME" >&2
        printf 'APT result without backports:\n%s\n' "$base_plan" >&2
        return 0
    fi

    printf 'APT result without backports:\n%s\n' "$base_plan" >&2
    return 1
}

build_debian_recipe() (
    recipe_file=$1
    destination=$2
    check_only=$3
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
    unset debian_source debian_backports debian_version debian_source_package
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

    if [[ ${debian_backports:-false} == true ]]; then
        backports="$VERSION_CODENAME-backports"
        printf 'deb https://deb.debian.org/debian %s main\n' "$backports" \
            > "$backports_sources"
        apt_driver update
        apt_options=(--release "$backports")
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
    if [[ ${debian_version:-} ]]; then
        local actual_version actual_source recipe_name="${recipe_file##*/}"
        actual_version="$(dpkg-parsechangelog -l source/debian/changelog -S Version)"
        actual_source="$(dpkg-parsechangelog -l source/debian/changelog -S Source)"
        if [[ $actual_version != "$debian_version" || $actual_source != "${debian_source_package:-${recipe_name%.pacscript}}" ]]; then
            printf 'The patched Debian changelog reports %s (%s). Check debian_version and debian_source_package.\n' \
                "$actual_source" "$actual_version" >&2
            exit 1
        fi
    fi
    if [[ $destination == /tmp/debstall-output ]]; then
        if [[ -d /tmp/debstall-input/build-deps ]]; then
            apt_driver "${apt_options[@]}" --no-install-recommends install /tmp/debstall-input/build-deps/*.deb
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
            build_debian_recipe "$dependency_path" "$dependency_output" false "$@" "$recipe_file"
        else
            (runtime_output=''; build_debian_recipe "$dependency_path" "$dependency_output" false "$@" "$recipe_file")
        fi
        apt_driver "${apt_options[@]}" --no-install-recommends install "$dependency_output/"*.deb
      done
      unset -n dependencies
    done
    printf 'Checking %s for %s in %s (%s)\n' "$debian_source" "$target_arch" "$target_suite" "$VERSION_CODENAME"
    apt_driver "${apt_options[@]}" --simulate build-dep ./source/debian/control
    if [[ $check_only == true ]]; then exit 0; fi

    apt_driver "${apt_options[@]}" build-dep ./source/debian/control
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

install -Dm644 -t /usr/share/debstall/libdebstall /tmp/debstall-input/libdebstall/*.py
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
    if apt_driver available spdx-licenses; then
        apt_driver --no-install-recommends install spdx-licenses
    else
        curl -fsSL 'https://deb.debian.org/debian/pool/main/s/spdx-licenses/spdx-licenses_3.27.0+ds-1_all.deb' -o /tmp/spdx-licenses.deb
        printf '%s  %s\n' 'e6693968d990377cd8ed2cda870937e9f952ee7c56e4f577c9c8ad6ba5914548' /tmp/spdx-licenses.deb | sha256sum --check
        apt_driver --no-install-recommends install /tmp/spdx-licenses.deb
    fi
    install -Dm755 -t /usr/share/debstall/scripts /tmp/debstall-input/scripts/*.sh
    install -d /usr/share/debstall/repo /usr/src/debstall /var/lib/debstall/metadata /var/log/debstall/error_log /tmp/debstall-output
    printf '%s\n' 'https://raw.githubusercontent.com/pacstall/pacstall-programs/master' > /usr/share/debstall/repo/debstallrepo
    cd /tmp/debstall-output
    cp /var/lib/dpkg/status /tmp/debstall-apt-status
    # The entire client already runs in the isolated rootfs.
    DEBSTALL_IN_CLEAN_BUILD=1 bash /usr/share/debstall/scripts/recipe-worker.sh build "/tmp/debstall-input/recipe/$2" </dev/null
    get_binaries
    apt_driver --simulate --status /tmp/debstall-apt-status install "${packages[@]}"
fi
RUN

deps='sudo,wget,unzip,git,zstd,iputils-ping,jq,distro-info-data,gettext,curl,ca-certificates,procps,python3-apt'
if [[ $mode == debian-source ]]; then
    deps='ca-certificates,curl,dpkg-dev,patch,python3-apt'
fi
runner=/bin/bash
if [[ $arch == i386 ]]; then runner='/usr/bin/linux32 /bin/bash'; fi
# mmdebstrap parses its special hook arguments as shell words.
hook_work="${work//\\/\\\\}"
hook_work="${hook_work//\"/\\\"}"
export_hook=()
if ! $check; then
    export_hook=("--customize-hook=copy-out /tmp/debstall-output \"$hook_work\"")
fi
TMPDIR="$chroot_tmp" mmdebstrap --mode=unshare --variant=buildd --architectures="$arch" --include="$deps" \
    --keyring=/usr/share/keyrings/debian-archive-keyring.gpg \
    --essential-hook="mkdir -p \"\$1/etc/ssl/certs\"" \
    --essential-hook='upload /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt' \
    --customize-hook="copy-in \"$hook_work/debstall-input\" /tmp" \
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

#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
builder_dir=$1
manifest=${2:?Specify a manifest containing one absolute recipe path per line}
shift 2
output=$PWD
format=human
flags=()
while (($#)); do
    case $1 in
        --output) output=$2; shift 2 ;;
        --print0) format=print0; shift ;;
        --suite|--arch|--config) flags+=("$1" "$2"); shift 2 ;;
        *) printf 'Unsupported batch option: %s\n' "$1" >&2; exit 2 ;;
    esac
done
fail() { printf 'makedebpkg: %s\n' "$*" >&2; exit 1; }
((EUID != 0)) || fail 'Run as a regular user without sudo'
work=$(mktemp -d "${DEBSTALL_TMPDIR:-/var/tmp}/makedebpkg-session.XXXXXXXX")
chmod 755 "$work"
created_outputs=()
published=false
cleanup_batch() {
    if ! $published; then
        for directory in "${created_outputs[@]}"; do rm -rf -- "$directory"; done
    fi
    rm -rf -- "$work"
}
trap cleanup_batch EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
mkdir "$work/session"
builder=/usr/bin/makedebpkg
[[ ! -x $builder_dir/bin/makedebpkg ]] || builder="$builder_dir/bin/makedebpkg"
count=0
suite='' arch='' cores='' backports=''
while IFS= read -r recipe || [[ $recipe ]]; do
    [[ $recipe == /* && -f $recipe ]] || fail 'Batch recipes must be absolute file paths'
    count=$((count + 1))
    "$builder" "${flags[@]}" --prepare-input "$work/session/$count" "$recipe" >&2
    mapfile -t job_config < "$work/session/$count/job"
    if [[ $suite ]]; then
        [[ $suite == "${job_config[3]}" && $arch == "${job_config[0]}" && $backports == "${job_config[6]}" ]] || fail 'Batch recipes require the same target suite, architecture and Backports configuration'
    fi
    arch=${job_config[0]} suite=${job_config[3]} cores=${job_config[4]} backports=${job_config[6]}
done < "$manifest"
((count)) || fail 'Empty batch manifest'
printf '%s\n' "$count" > "$work/session/count"
cp "$builder_dir/lib/batch-run.sh" "$work/session/run"
deps='sudo,wget,unzip,git,zstd,iputils-ping,aptitude,jq,distro-info-data,gettext,curl,ca-certificates,procps,dpkg-dev,patch'
hook_work=${work//\\/\\\\}
hook_work=${hook_work//\"/\\\"}
runner=/bin/bash
[[ $arch != i386 ]] || runner='/usr/bin/linux32 /bin/bash'
# Each session owns its chroot. Its APT archives and installed tools are retained between jobs.
TMPDIR="${job_config[5]}" mmdebstrap --mode=unshare --variant=buildd --architectures="$arch" --include="$deps" \
    --keyring=/usr/share/keyrings/debian-archive-keyring.gpg \
    --essential-hook='mkdir -p "$1/etc/ssl/certs"' \
    --essential-hook='upload /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt' \
    --customize-hook="copy-in \"$hook_work/session\" /tmp" \
    --customize-hook="chroot \"\$1\" /usr/bin/env -i DEBSTALL_BUILD_CORES=$cores $runner /tmp/session/run" \
    --customize-hook="copy-out /tmp/session-output \"$hook_work\"" \
    "$suite" /dev/null https://deb.debian.org/debian >&2
mkdir -p "$output"
output=$(realpath "$output")
source "$builder_dir/lib/artifacts.sh"
# Serialize publication into this directory and reject existing job paths before
# creating any output. An interrupted publication removes this batch’s outputs.
exec {output_lock}<"$output"
flock "$output_lock"
for ((job=1; job<=count; job++)); do
    [[ ! -e $output/$job && ! -L $output/$job ]] || fail "Output already exists: $output/$job"
done
shopt -s nullglob
packages=("$work/session-output/"*/*.deb)
((${#packages[@]})) || fail 'No batch artifacts'
# Job directories keep split outputs attributable even when names overlap.
for ((job=1; job<=count; job++)); do
    mkdir "$output/$job"
    created_outputs+=("$output/$job")
    packages=("$work/session-output/$job/"*.deb)
    ((${#packages[@]})) || fail "No artifacts for batch job $job"
    publish_artifacts "$output/$job" "$format" "${packages[@]}"
done
published=true

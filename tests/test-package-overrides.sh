#!/bin/bash
set -eo pipefail
stacktrace() { :; }
scripts="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../misc/scripts" && pwd)"
source "$scripts/srcinfo.sh"
eval "$(sed -n '/^function package_override() {$/,/^}$/p' "$scripts/package-base.sh")"
eval "$(sed -n '/^function array.contains() {$/,/^}$/p' "$scripts/../../debstall")"
sudo() { command "$@"; }
work_test=$(mktemp -d)
trap 'rm -rf -- "$work_test"' EXIT
PACDIR="$work_test/debstall"
srcinfile="$work_test/.SRCINFO"
safeenv="$work_test/environment"
CARCH=amd64 AARCH=x86_64 DISTRO=debian:trixie
pkgbase=rust-bin
cat > "$srcinfile" <<'INFO'
pkgbase = rust-bin
    autodepends = true
    arch = amd64
    arch = i386

pkgname = rust-clippy
    depends = rustc=1.93.1-pacstall2
    depends = cargo=1.93.1-pacstall2

pkgname = libstd-rust-dev
    coinstallable = true

pkgname = rust-src
    arch = all
    autodepends = false
INFO
# The real package loop has local variables shadowing values from the first package.
depends=("stale-global-compiler")
priority=stale-global-priority
check_local_overrides() {
 local depends=("stale-local-tool") arch=("amd64") priority=optional
 pacname=rust-clippy
 package_override
 [[ ${depends[0]} == rustc=1.93.1-pacstall2 ]]
 pacname=rust-src
 package_override
 [[ -z ${depends[*]} ]]
 [[ ! -v priority ]]
 [[ ${arch[*]} == all ]]
 [[ $autodepends == false ]]
 source "$safeenv"
 [[ $autodepends == false ]]
 [[ -z ${depends[*]} ]]
 [[ ! -v priority ]]
 pacname=libstd-rust-dev
 package_override
 [[ $coinstallable == true && $autodepends == true ]]
 pacname=rust-clippy
 package_override
 [[ ! -v coinstallable ]]
 [[ ${depends[1]} == cargo=1.93.1-pacstall2 ]]
 [[ ${arch[*]} == 'amd64 i386' ]]
}
check_local_overrides
printf '%s\n' 'PASS: split package values reset without exposing stale global values'

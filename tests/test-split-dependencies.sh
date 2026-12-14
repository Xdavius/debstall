#!/bin/bash
set -eo pipefail
stacktrace() { :; }
fancy_message() { :; }
dpkg() { [[ $1 == --print-architecture ]] && printf "amd64\n"; }
scripts="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../misc/scripts" && pwd)"
source "$scripts/version-constraints.sh"
eval "$(sed -n '/^function check_apt_dep() {$/,/^}$/p' "$scripts/build.sh")"
eval "$(sed -n '/^function array.contains() {$/,/^}$/p' "$scripts/runtime.sh")"
source "$scripts/source-install.sh"
work_test=$(mktemp -d)
trap 'rm -rf -- "$work_test"' EXIT
PACDIR="$work_test/package"
pacname=rustc
pkgbase=rust-bin
pkgname=(rustc libstd-rust-dev)
dep_const.apt_status() { touch "$work_test/apt-query"; printf "%s\n" missing; }
DEBSTALL_INSTALL=0
DEBSTALL_IN_CLEAN_BUILD=1
check_apt_dep 'libstd-rust-dev=1.93.1-pacstall2'
grep -Fxq 'libstd-rust-dev=1.93.1-pacstall2' "${PACDIR}-deps-${pacname}"
[[ ! -e $work_test/apt-query ]]
check_apt_dep 'external-library>=1'
[[ -f $work_test/apt-query ]]
rm -f "$work_test/apt-query"
DEBSTALL_INSTALL=1
check_apt_dep 'libstd-rust-dev=1.93.1-pacstall2'
[[ -f $work_test/apt-query ]]
for declaration in 'multiarch=false' 'multiarch="false"' "multiarch='false'"; do
 printf '%s\n' "$declaration" > "$work_test/recipe"
 row="$(recipe_install_plan "$work_test/recipe" example amd64 trixie build '' --)"
 IFS=$'\t' read -r route fingerprint native optional <<< "$row"
 [[ $route == clean && $native == amd64 && -z $optional ]]
done
for declaration in 'pkgname=example' '# multiarch=false'; do
 printf '%s\n' "$declaration" > "$work_test/recipe"
 row="$(recipe_install_plan "$work_test/recipe" example amd64 trixie build '' --)"
 IFS=$'\t' read -r route fingerprint native optional <<< "$row"
 [[ $route == clean && $native == amd64 && $optional == i386 ]]
done
printf '%s\n' 'PASS: native-only recipe flag and deferred sibling dependency validation'

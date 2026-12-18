#!/bin/bash
set -euo pipefail
source "$(dirname -- "${BASH_SOURCE[0]}")/../apps/debstall-sh/scripts/source-install.sh"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
DEBSTALL_INSTALL=1
DISABLE_PROMPTS=no
host_backports_suite=''
host_debian_codename() { printf 'trixie\n'; }
apt-get() {
    printf '%s\n' "$*" >> "$work/apt"
    if [[ $1 == indextargets ]]; then
        [[ ! -e $work/query-error ]] || return 1
        printf 'trixie\n'
        [[ ! -e $work/enabled ]] || printf 'trixie-backports\n'
    elif [[ ${APT_UPDATE_FAIL:-no} == yes ]]; then
        return 1
    fi
    return 0
}
debstall-sh() {
    [[ $* == '-IP debian-backports-repo' ]]
    printf '%s\n' "$*" >> "$work/install"
    [[ ${REPO_ENABLE:-yes} != yes ]] || touch "$work/enabled"
}

for setting in '' 'debian_backports = false' '# debian_backports = true' 'pkgdesc="debian_backports = true"'; do
    printf '%s\n' "$setting" > "$work/recipe.debscript"
    prepare_host_backports "$work/recipe.debscript"
    [[ ! -e $work/apt && ! -e $work/install && ! $host_backports_suite ]]
done
printf 'debian_backports = true # use backports\n' > "$work/recipe.debscript"
DEBSTALL_INSTALL=0
prepare_host_backports "$work/recipe.debscript"
[[ ! -e $work/apt ]]
DEBSTALL_INSTALL=1

if prepare_host_backports "$work/recipe.debscript" <<< n; then exit 1; fi
[[ ! -e $work/install ]]
DISABLE_PROMPTS=yes
if prepare_host_backports "$work/recipe.debscript" <<< y; then exit 1; fi
[[ ! -e $work/install ]]
DISABLE_PROMPTS=no
touch "$work/query-error"
if prepare_host_backports "$work/recipe.debscript" <<< y; then exit 1; fi
[[ ! -e $work/install ]]
rm "$work/query-error"

REPO_ENABLE=no
if prepare_host_backports "$work/recipe.debscript" <<< y; then exit 1; fi
[[ ! -e $work/enabled ]]
REPO_ENABLE=yes
prepare_host_backports "$work/recipe.debscript" <<< y
[[ $host_backports_suite == trixie-backports ]]
grep -Fxq -- '-o APT::Update::Error-Mode=any update' "$work/apt"
rm "$work/install"
DISABLE_PROMPTS=yes
prepare_host_backports "$work/recipe.debscript" </dev/null
[[ ! -e $work/install ]]
APT_UPDATE_FAIL=yes
if prepare_host_backports "$work/recipe.debscript"; then exit 1; fi
unset APT_UPDATE_FAIL

apt-get() {
    printf '%s\n' "$*" >> "$work/transaction"
    if [[ $1 == -s ]]; then
        [[ ${PLAN_FAIL:-no} != all ]] || return 1
        [[ ${PLAN_FAIL:-no} != base || $* == *'-t trixie-backports'* ]] || return 1
    fi
}
install_source_packages trixie-backports --no-remove --reinstall install example.deb
[[ $(wc -l < "$work/transaction") == 2 ]]
if grep -q -- '-t' "$work/transaction"; then exit 1; fi
rm "$work/transaction"
PLAN_FAIL=base
install_source_packages trixie-backports --no-remove --reinstall install example.deb
grep -Fxq -- '-t trixie-backports --no-remove --reinstall install example.deb' "$work/transaction"
for suite in '' trixie-backports; do
    rm "$work/transaction"
    PLAN_FAIL=all
    if install_source_packages "$suite" --no-remove install example.deb; then exit 1; fi
    if grep -qv '^-s ' "$work/transaction"; then exit 1; fi
done
printf '%s\n' 'PASS: explicit backports flag, host installation only, consent, repository verification and scoped APT fallback'

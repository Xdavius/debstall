#!/bin/bash
set -euo pipefail

scripts="$(dirname -- "${BASH_SOURCE[0]}")/../apps/debstall-sh/scripts"
source "$scripts/apt-repo.sh"
source "$scripts/package-groups.sh"
source "$scripts/../../makedebpkg/scripts/package-repository.sh"

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
(
    mkdir "$work/sources"
    printf 'Test public key\n' > "$work/sources/key.gpg"
    apt_repo_url='https://example.invalid/debian/'
    apt_repo_key=key.gpg
    apt_repo_packages=('demo-driver: Open modules' 'demo-toolkit')
    apt_repo_write_package test-repo "$work/flat" "$work/sources" amd64
    cmp "$work/sources/key.gpg" "$work/flat/usr/share/keyrings/test-repo.gpg"
    source_file="$work/flat/etc/apt/sources.list.d/test-repo.sources"
    grep -Fxq 'Suites: /' "$source_file"
    grep -Fxq 'Architectures: amd64' "$source_file"
    grep -Fxq 'Signed-By: /usr/share/keyrings/test-repo.gpg' "$source_file"
    printf '%s\ndemo-driver\tOpen modules\ndemo-toolkit\t\n' "$apt_repo_url" |
        cmp - "$work/flat/usr/share/debstall/apt-repositories/test-repo.list"

    apt_repo_suite=trixie
    apt_repo_components=(main contrib)
    apt_repo_packages=()
    apt_repo_write_package test-repo "$work/named" "$work/sources" all
    source_file="$work/named/etc/apt/sources.list.d/test-repo.sources"
    grep -Fxq 'Suites: trixie' "$source_file"
    grep -Fxq 'Components: main contrib' "$source_file"
    if grep -q '^Architectures:' "$source_file"; then exit 1; fi

    apt_repo_suite='trixie trixie-updates'
    apt_repo_write_package test-repo "$work/multiple" "$work/sources" all
    grep -Fxq 'Suites: trixie trixie-updates' "$work/multiple/etc/apt/sources.list.d/test-repo.sources"
    apt_repo_suite='trixie /'
    if apt_repo_write_package test-repo "$work/mixed" "$work/sources" all 2>/dev/null; then exit 1; fi
    [[ ! -e $work/mixed ]]
    apt_repo_suite=$'trixie\nTrusted: yes'
    if apt_repo_write_package test-repo "$work/injected" "$work/sources" all 2>/dev/null; then exit 1; fi
    [[ ! -e $work/injected ]]
    apt_repo_suite=trixie

    apt_repo_components=()
    if apt_repo_write_package test-repo "$work/bad-suite" "$work/sources" amd64 2>/dev/null; then exit 1; fi
    apt_repo_suite=/
    apt_repo_packages=('demo-driver' 'demo-driver: Duplicate')
    if apt_repo_write_package test-repo "$work/duplicate" "$work/sources" amd64 2>/dev/null; then exit 1; fi
    [[ ! -e $work/bad-suite && ! -e $work/duplicate ]]
    printf '%s\n' 'PASS: declarative APT source, key, menu and validation'
)
SCRIPTDIR="$work/share"
METADIR="$work/metadata"
mkdir -p "$SCRIPTDIR/apt-repositories" "$METADIR" "$work/downloads"
repo_manifest="$SCRIPTDIR/apt-repositories/test-repo.list"
repo_apt_config="$work/apt.conf"
printf '%s\ndemo\tDevelopment tools\n' https://example.invalid/debian/ > "$repo_manifest"
DISABLE_PROMPTS=yes

dpkg() { [[ $1 == --print-architecture ]] && printf 'amd64\n'; }
dpkg-query() {
    case "$*" in
        *'X-Debstall-Kind}|'*test-repo)
            printf 'installed|repository|'
            if [[ -s $work/selected ]]; then cat "$work/selected"; fi
            ;;
        *)
            printf 'test-repo|all|1.0-1|installed|test-repo|test-repo|repository|'
            if [[ -s $work/selected ]]; then cat "$work/selected"; fi
            printf '\n'
            if [[ -s $work/installed ]]; then printf 'demo|amd64|%s|installed||||\n' "$(< "$work/installed")"; fi
            ;;
    esac
}

apt_repo_candidates() {
    [[ $1 == https://example.invalid/debian/ ]] || return 1
    if [[ $2 == demo ]]; then
        printf 'demo\t1.0-1\tamd64'
        if [[ ${repo_download_dir:-} ]]; then
            touch "$repo_download_dir/demo.deb"
            printf '\t%s' "$repo_download_dir/demo.deb"
        fi
        printf '\n'
    fi
}

dpkg-deb() {
    case "$3" in
        Package) printf demo ;;
        Version) printf '1.0-1' ;;
        Architecture) printf amd64 ;;
        *) return 1 ;;
    esac
}

apt-get() { printf '%s\n' "$*" >> "$work/apt"; }

declare -a repo_selection=() repo_archives=() replacements=()
declare -A targets=()
apt_repo_plan_selection test-repo "$work" select </dev/null | grep -F 'Select packages later' >/dev/null
[[ ! -e $work/apt ]]
if apt_repo_plan_selection test-repo "$work" select missing 2>/dev/null; then exit 1; fi
[[ ! -e $METADIR/missing ]]
apt_repo_plan_selection test-repo "$work" select demo
[[ ${repo_selection[*]} == demo:amd64 && ${targets[demo:amd64]} == 1.0-1 && ${repo_archives[0]} == "$work/downloads/demo.deb" ]]
printf '%s' "${repo_selection[*]}" > "$work/selected"
printf '1.1-1\n' > "$work/installed"
package_group_list | grep -F 'demo:amd64  1.1-1' >/dev/null
package_group_flat | grep -Fx demo >/dev/null
: > "$work/installed"
[[ $(package_group_flat) == test-repo ]]
apt_repo_check_plan $'Remv test-repo:amd64 [1.0-1]\nInst replacement-repo (1.0-1 local-deb)' test-repo
if apt_repo_check_plan $'Purg test-repo [1.0-1]\nRemv selected-driver:amd64 [1.0-1]' test-repo 2>"$work/refusal"; then exit 1; fi
grep -Fq 'APT would remove selected-driver' "$work/refusal"
printf '%s\n' 'PASS: selection from temporary indexes, live dpkg groups and replacement safety'

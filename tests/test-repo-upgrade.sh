#!/bin/bash
set -euo pipefail

stacktrace() { :; }
scripts="$(dirname -- "${BASH_SOURCE[0]}")/../misc/scripts"
source "$scripts/version-constraints.sh"
source "$scripts/repo-upgrade.sh"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
SCRIPTDIR="$work/share"
METADIR="$work/metadata"
CDISTRO=debian:trixie
mkdir -p "$SCRIPTDIR/repo" "$METADIR"
for package in gpu-repo other-repo; do printf '1.0-pacstall1\n' > "$work/$package"; done
plan=$'repo\tgpu-repo\tgpu-repo\t1.0-pacstall1\t1.0-debstall2\thttps://example.invalid/preferred\nissue\told-repo\tincompatible_release\thttps://example.invalid/alternative\nrepo\tother-repo\tother-repo\t1.0-pacstall1\t1.1-debstall1\thttps://example.invalid/alternative'

fancy_message() { shift; printf "$1\n" "${@:2}"; }
ask() { answer=1; }
verify_upgrade_candidate() { [[ ! -e $work/candidate-changed ]]; }
dpkg-query() { printf 'installed\t%s' "$(< "$work/${*: -1}")"; }

if ! command -v dpkg >/dev/null; then
    # These numeric fixture versions have the same ordering with sort -V.
    dpkg() {
        [[ $1 == --compare-versions ]] || return 1
        local lowest
        lowest="$(printf '%s\n' "$2" "$4" | sort -V | sed -n '1p')"
        case $3 in
            le) [[ $lowest == "$2" ]] ;;
            lt) [[ $2 != "$4" && $lowest == "$2" ]] ;;
            ge) [[ $lowest == "$4" ]] ;;
        esac
    }
fi

[[ $(recipe_debian_version nvidia-repo 1.1 5 '') == 1.1-debstall5 ]]
[[ $(recipe_debian_version tool-git 1.0 '' 2 abcdef01) == 2:1.0-pacstall1~gitabcdef01 ]]
repo_version_upgrade_available 1.1-pacstall5 1.1-debstall5
for version in 1.1-pacstall6 1.2-pacstall1 1.1-debstall5; do
    if repo_version_upgrade_available "$version" 1.1-debstall5; then exit 1; fi
done

(
    source <(sed -n '/^function install_deb() {$/,/^}$/p' "$scripts/build.sh")
    DEBSTALL_INSTALL=1 pacname=gpu-repo STAGEDIR="$work" PACDIR="$work/source" priority=optional
    apt_repo_url=https://example.invalid/debian/
    installed=1.1-pacstall5
    dpkg-query() { printf 'installed\t%s' "$installed"; }
    dpkg-deb() { printf '%s' "gpu-repo:all=$candidate"; }
    apt_host_artifact() { printf '%s\n' "$*" >> "$work/host-apt"; }
    sudo() { printf '%s\n' "$*" >> "$work/host-apt"; }
    candidate=1.1-debstall4
    if install_deb gpu-repo "$candidate" all > "$work/refused"; then exit 1; fi
    grep -Fq 'Refusing to downgrade gpu-repo' "$work/refused"
    [[ ! -e $work/host-apt ]]

    candidate=1.1-debstall5
    install_deb gpu-repo "$candidate" all
    grep -Fq 'rebuild ' "$work/host-apt"
)

install_repo_upgrade() {
    printf 'install %s %s\n' "$1" "$2" >> "$work/actions"
    if [[ -e $work/fail && $1 == other-repo ]]; then return 1; fi
    if [[ -e $work/stale && $1 == gpu-repo ]]; then return 0; fi
    case "$1" in
        gpu-repo) printf '1.0-debstall2\n' > "$work/$1" ;;
        other-repo) printf '1.1-debstall1\n' > "$work/$1" ;;
    esac
}
refresh_apt_indexes() { printf '%s\n' 'refresh indexes' >> "$work/actions"; }

repo_upgrades_available=false
repo_upgrades_applied=false
LIST_ONLY=true
upgrade_repository_recipes "$plan" > "$work/list"
grep -Fq 'gpu-repo can be upgraded from 1.0-pacstall1 to 1.0-debstall2' "$work/list"
grep -Fq 'No compatible version of repository recipe old-repo was found for debian:trixie' "$work/list"
grep -Fq 'other-repo can be upgraded' "$work/list"
[[ ! -e $work/actions && $repo_upgrades_available == true && $repo_upgrades_applied == false ]]

LIST_ONLY=''
repo_upgrades_available=false
upgrade_repository_recipes "$plan" > /dev/null
diff -u - "$work/actions" <<'EXPECTED'
install gpu-repo https://example.invalid/preferred
install other-repo https://example.invalid/alternative
refresh indexes
EXPECTED

for package in gpu-repo other-repo; do printf '1.0-pacstall1\n' > "$work/$package"; done
: > "$work/actions"
touch "$work/fail"
repo_upgrades_applied=false
if upgrade_repository_recipes "$plan" > "$work/failure"; then exit 1; fi
grep -Fq 'Could not upgrade APT repository other-repo' "$work/failure"
[[ $(tail -n1 "$work/actions") == 'refresh indexes' ]]
# Detect a stale plan before applying and a legacy build that was left installed.
rm -- "$work/fail"
printf '1.0-pacstall2\n' > "$work/gpu-repo"
repo_upgrades_applied=false
if upgrade_repository_recipes "$plan" > "$work/stale-log"; then exit 1; fi
grep -Fq 'Installed version of gpu-repo changed during preparation' "$work/stale-log"
same_revision=$'repo\tgpu-repo\tgpu-repo\t1.0-pacstall2\t1.0-debstall2\thttps://example.invalid/preferred'
touch "$work/candidate-changed"
if upgrade_repository_recipes "$same_revision" > "$work/stale-log"; then exit 1; fi
grep -Fq 'The update candidate for gpu-repo changed during preparation' "$work/stale-log"
rm -- "$work/candidate-changed"
touch "$work/stale"
if upgrade_repository_recipes "$same_revision" > "$work/stale-log"; then exit 1; fi
grep -Fq 'Could not verify the upgraded version of APT repository gpu-repo' "$work/stale-log"
[[ $repo_upgrades_applied == false ]]
printf '%s\n' 'PASS: repository priority, plan verification and APT refresh ordering'

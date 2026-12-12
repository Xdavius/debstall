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
printf '%s\n' https://example.invalid/preferred https://example.invalid/alternative > "$SCRIPTDIR/repo/debstallrepo"
printf '_remoterepo="https://example.invalid/preferred"\n' > "$METADIR/gpu-repo"
touch "$METADIR/old-repo" "$METADIR/other-repo"
for package in gpu-repo old-repo other-repo; do printf '1.0-pacstall1\n' > "$work/$package"; done

repo.format() { printf '%s\n' "$1"; }
repo.unraw() { pURL="$1"; pBRANCH=''; }
fancy_message() { shift; printf "$1\n" "${@:2}"; }
ask() { answer=1; }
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

calc_repo_ver() {
    [[ $3 == compatible ]]
    case "$1 $2" in
        'https://example.invalid/preferred gpu-repo') comp_repo_ver=1.0-debstall2 ;;
        'https://example.invalid/alternative gpu-repo')
            printf '%s\n' 'Unexpected fallback from the recorded repository' >&2
            exit 1
            ;;
        'https://example.invalid/alternative other-repo') comp_repo_ver=1.1-debstall1 ;;
        *) return 1 ;;
    esac
}

install_repo_upgrade() {
    printf 'install %s %s\n' "$1" "$2" >> "$work/actions"
    if [[ -e $work/fail && $1 == other-repo ]]; then return 1; fi
    if [[ -e $work/stale && $1 == gpu-repo ]]; then return 0; fi
    case "$1" in
        gpu-repo) printf '1.0-debstall2\n' > "$work/$1" ;;
        other-repo) printf '1.1-debstall1\n' > "$work/$1" ;;
    esac
}
apt-get() { printf 'apt-get %s\n' "$*" >> "$work/actions"; }

repo_upgrades_available=false
repo_upgrades_applied=false
LIST_ONLY=true
printf '_upgrade=false\n' >> "$METADIR/gpu-repo"
upgrade_repository_recipes /test/debstall gpu-repo > "$work/hold"
[[ ! -s $work/hold && ! -e $work/actions && $repo_upgrades_available == false ]]
sed -i '/^_upgrade=/d' "$METADIR/gpu-repo"

upgrade_repository_recipes /test/debstall gpu-repo old-repo other-repo > "$work/list"
grep -Fq 'gpu-repo can be upgraded from 1.0-pacstall1 to 1.0-debstall2' "$work/list"
grep -Fq 'No compatible version of repository recipe old-repo was found for debian:trixie' "$work/list"
grep -Fq 'other-repo can be upgraded' "$work/list"
[[ ! -e $work/actions && $repo_upgrades_available == true && $repo_upgrades_applied == false ]]

LIST_ONLY=''
repo_upgrades_available=false
upgrade_repository_recipes /test/debstall gpu-repo other-repo > /dev/null
diff -u - "$work/actions" <<'EXPECTED'
install gpu-repo https://example.invalid/preferred
install other-repo https://example.invalid/alternative
apt-get -o APT::Update::Error-Mode=any update
EXPECTED

for package in gpu-repo other-repo; do printf '1.0-pacstall1\n' > "$work/$package"; done
: > "$work/actions"
touch "$work/fail"
repo_upgrades_applied=false
if upgrade_repository_recipes /test/debstall gpu-repo other-repo > "$work/failure"; then exit 1; fi
grep -Fq 'Could not upgrade APT repository other-repo' "$work/failure"
[[ $(tail -n1 "$work/actions") == 'apt-get -o APT::Update::Error-Mode=any update' ]]
# A legacy package that survived the install still sorts higher in dpkg.
rm -- "$work/fail"
printf '1.0-pacstall2\n' > "$work/gpu-repo"
touch "$work/stale"
repo_upgrades_applied=false
if upgrade_repository_recipes /test/debstall gpu-repo > "$work/stale-log"; then exit 1; fi
grep -Fq 'Could not verify the upgraded version of APT repository gpu-repo' "$work/stale-log"
[[ $repo_upgrades_applied == false ]]
printf '%s\n' 'PASS: repository priority, read-only listing, compatibility and APT refresh ordering'

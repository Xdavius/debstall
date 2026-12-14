#!/bin/bash
set -euo pipefail

scripts="$(dirname -- "${BASH_SOURCE[0]}")/../misc/scripts"
source "$scripts/apt-repo.sh"
source "$scripts/package-groups.sh"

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
mkdir -p "$SCRIPTDIR/apt-repositories" "$METADIR" "$work/bin"
root="$(cd -- "$scripts/../.." && pwd)"
ln -s -- "$root/libdebstall" "$SCRIPTDIR/libdebstall"
cat > "$work/bin/dpkg-query" <<'SH'
#!/bin/bash
dpkg-query "$@"
SH
chmod +x "$work/bin/dpkg-query"
export PATH="$work/bin:$PATH" work
printf '%s\n' https://example.invalid/debian/ > "$SCRIPTDIR/apt-repositories/test-repo.list"
printf 'demo\tDevelopment tools\nmissing\tUnavailable\n' >> "$SCRIPTDIR/apt-repositories/test-repo.list"
printf '_name="test-repo"\n_pkgbase="test-repo"\n_version="1.0-1"\n' > "$METADIR/test-repo"
DISABLE_PROMPTS=yes

dpkg-query() {
    case ${*: -1} in
        test-repo) printf 'installed\n' ;;
        extra:amd64)
            printf 'demo\tamd64\t1.0-1\tinstalled\nextra\tamd64\t0.9-1\tinstalled\n'
            ;;
        demo:amd64)
            if [[ $# == 4 ]]; then
                printf 'demo\tamd64\t1.0-1\tinstalled\n'
            else
                printf 'installed\t1.0-1\tamd64\n'
            fi
            ;;
        *)
            printf 'test-repo\tall\t1.0-1\tinstalled\n'
            [[ ! -s $work/installed ]] || printf 'demo\tamd64\t%s\tinstalled\n' "$(< "$work/installed")"
            ;;
    esac
}

export -f dpkg-query

apt_repo_candidates() {
    [[ $1 == https://example.invalid/debian/ ]] || return 1
    if [[ $2 == demo ]]; then
        printf 'demo\t1.0-1\tamd64\n'
        if [[ ${3:-} == extra ]]; then
            printf 'extra\t1.0-1\tamd64\n'
        fi
    fi
}

apt-get() {
    printf '%s\n' "$*" >> "$work/apt"
    if [[ $1 == -y ]]; then
        [[ ! -e $work/fail ]] || return 1
        printf '1.0-1\n' > "$work/installed"
    fi
}

cat > "$work/bin/apt-get" <<'SH'
#!/bin/bash
apt-get "$@"
SH
cat > "$work/bin/sudo" <<'SH'
#!/bin/bash
[[ ${1:-} != -n ]] || shift
[[ ${1:-} == apt-get || ${1:-} == /usr/bin/python3 ]] || exit 1
exec "$@"
SH
chmod +x "$work/bin/apt-get" "$work/bin/sudo"
export -f apt-get
refresh_apt_indexes() { apt-get update; }
apt_host_artifact() { apt-get -s install "$2"; }
python3() {
    if [[ $2 == */planning_adapter.py && $3 == apply ]]; then
        while [[ $1 != -- ]]; do shift; done
        shift
        apt-get -s "$@" && apt-get -y "$@"
    else
        command python3 "$@"
    fi
}

apt_repo_select_packages test-repo </dev/null | grep -F 'Select packages later' >/dev/null
[[ ! -e $work/apt ]]
# Explicit names can select another package from the same APT repository.
printf '%s\n' https://example.invalid/debian/ missing > "$SCRIPTDIR/apt-repositories/test-repo.list"
if apt_repo_select_packages test-repo missing 2>/dev/null; then exit 1; fi
[[ ! -e $METADIR/missing ]]
touch "$work/fail"
if apt_repo_select_packages test-repo demo; then exit 1; fi
[[ ! -e $METADIR/demo ]]
rm -- "$work/fail"
if apt_repo_select_packages test-repo demo extra 2>"$work/verify-error"; then exit 1; fi
grep -Fq 'Could not confirm installation of extra:amd64=1.0-1' "$work/verify-error"
[[ ! -e $METADIR/demo && ! -e $METADIR/extra ]]
apt_repo_select_packages test-repo demo
grep -Fxq -- '-s --no-remove --reinstall install demo:amd64=1.0-1' "$work/apt"
grep -Fxq '_apt_repo_uri="https://example.invalid/debian/"' "$METADIR/demo"
grep -Fxq '_pkgbase="test-repo"' "$METADIR/demo"

printf '1.1-1\n' > "$work/installed"
package_group_list | grep -F 'demo:amd64  1.1-1' >/dev/null
package_group_flat | grep -Fx demo >/dev/null
: > "$work/installed"
[[ $(package_group_flat) == test-repo ]]
(
    apt-get() { printf '%s\n' 'Remv test-repo:amd64 [1.0-1]' 'Inst replacement-repo (1.0-1 local-deb)'; }
    apt_repo_check_replacement /test/replacement-repo.deb test-repo
    apt-get() { printf '%s\n' 'Purg test-repo [1.0-1]' 'Remv selected-driver:amd64 [1.0-1]'; }
    if apt_repo_check_replacement /test/replacement-repo.deb test-repo 2>"$work/refusal"; then exit 1; fi
    grep -Fq 'APT would remove selected-driver' "$work/refusal"
)
printf '1.1-1\n' > "$work/installed"
apt_repo_reassign_members replacement-repo test-repo
grep -Fxq '_pkgbase="test-repo"' "$METADIR/demo"

# The old repository no longer exists after APT replaces it.
dpkg-query() {
    if [[ ${*: -1} == test-repo ]]; then return 1; fi
    printf 'demo\tamd64\t1.1-1\tinstalled\n'
}
rm -- "$METADIR/test-repo"
apt_repo_reassign_members replacement-repo test-repo
grep -Fxq '_pkgbase="replacement-repo"' "$METADIR/demo"
grep -Fxq '_apt_repo_uri="https://example.invalid/debian/"' "$METADIR/demo"
package_group_list | grep -Fx 'replacement-repo' >/dev/null
printf '%s\n' 'PASS: optional selection, APT failure, live list and repository replacement'

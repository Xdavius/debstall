#!/bin/bash
set -euo pipefail
source "$(dirname -- "${BASH_SOURCE[0]}")/../apps/debstall-sh/scripts/source-install.sh"
work_test=$(mktemp -d)
trap 'rm -rf -- "$work_test"' EXIT
printf 'pkgname=example\n' > "$work_test/example.pacscript"
SUDO_USER=builder
DEBSTALL_INSTALL=0
DISABLE_PROMPTS=yes
TEST_BUILT="$work_test/built"
TEST_COPIED="$work_test/copied"
install() { mkdir -p -- "${@: -1}"; }
dpkg() { [[ $1 != --print-architecture ]] || printf 'amd64\n'; }
curl() {
    local destination='' url=${@: -1}
    while (($#)); do
        if [[ $1 == -o ]]; then destination=$2; shift; fi
        shift
    done
    if [[ $url == */.debstall-files ]]; then
        printf '%s' "$TEST_LIST" > "$destination"
        printf '%s' "$TEST_HTTP"
    else
        printf 'patch payload\n' > "$destination"
    fi
}
runuser() {
    touch "$TEST_BUILT"
    # Inspect the recipe tree before the build. Stop before any compilation.
    cp -a -- "${@: -1}" "${TEST_COPIED}.pacscript"
    cp -a -- "$(dirname -- "${@: -1}")" "$TEST_COPIED"
    return 1
}
for TEST_HTTP in 200 404 500; do
    TEST_LIST=''
    rm -rf -- "$TEST_BUILT" "$TEST_COPIED" "${TEST_COPIED}.pacscript"
    if install_debian_source_recipe "$work_test/example.pacscript" example https://example.invalid/repo "$work_test"; then
        printf '%s\n' 'Mock builder should have stopped before compilation' >&2
        exit 1
    fi
    if [[ $TEST_HTTP == 500 ]]; then
        [[ ! -e $TEST_BUILT ]]
    else
        [[ -e $TEST_BUILT ]]
    fi
done
TEST_HTTP=200
TEST_LIST=$'patches/fix.patch\n'
rm -rf -- "$TEST_BUILT" "$TEST_COPIED" "${TEST_COPIED}.pacscript"
install_debian_source_recipe "$work_test/example.pacscript" example https://example.invalid/repo "$work_test" && exit 1
[[ -f $TEST_COPIED/patches/fix.patch ]]
TEST_LIST=$'../escape\n'
rm -f -- "$TEST_BUILT"
install_debian_source_recipe "$work_test/example.pacscript" example https://example.invalid/repo "$work_test" && exit 1
[[ ! -e $TEST_BUILT ]]
printf '%s\n' 'PASS: optional manifest, download errors and safe sidecar paths'

mkdir "$work_test/output"
DISABLE_PROMPTS=no
fancy_message() { :; }
select_options() {
    [[ $2 == 1 && $3 == architectures ]] || return 1
    printf '%s\n' "$TEST_SELECTION" > "${PACDIR}-selectopts-architectures-${pkgbase}"
}
runuser() {
    if [[ $4 == cp || $4 == cat ]]; then
        shift 3
        "$@"
        return
    fi
    local architecture='' output='' print0=false
    [[ $4 == makedebpkg ]] || return 1
    while (($#)); do
        case "$1" in
            --arch) architecture=$2; shift ;;
            --output) output=$2; shift ;;
            --print0) print0=true ;;
        esac
        shift
    done
    [[ -n $architecture && -d $output ]] && $print0 || return 1
    touch "$output/example_$architecture.deb"
    touch "$output/unlisted.deb"
    if [[ ${TEST_FOREIGN_PATH:-} ]]; then
        printf '%s\0' "$output/../unlisted.deb"
    else
        printf '%s\0' "$output/example_$architecture.deb"
    fi
}
dpkg-deb() {
    case "$3" in
        Package) printf example ;;
        Version) printf '1.0' ;;
        Architecture) printf all ;;
        *) return 1 ;;
    esac
}
makedebpkg() { [[ $1 == --annotate ]]; }
TEST_SELECTION=1
install_debian_source_recipe "$work_test/example.pacscript" example '' "$work_test/output"
[[ -f $work_test/output/example_amd64.deb && -f $work_test/output/example_i386.deb && ! -e $work_test/output/unlisted.deb ]]

TEST_SELECTION=0
rm -- "$work_test/output/"*.deb
install_debian_source_recipe "$work_test/example.pacscript" example '' "$work_test/output"
[[ -f $work_test/output/example_amd64.deb && ! -e $work_test/output/example_i386.deb ]]

TEST_SELECTION=1
rm -- "$work_test/output/"*.deb
printf 'multiarch=false\n' >> "$work_test/example.pacscript"
install_debian_source_recipe "$work_test/example.pacscript" example '' "$work_test/output"
[[ -f $work_test/output/example_amd64.deb && ! -e $work_test/output/example_i386.deb ]]
rm -- "$work_test/output/"*.deb
if TEST_FOREIGN_PATH=1 install_debian_source_recipe "$work_test/example.pacscript" example '' "$work_test/output"; then exit 1; fi
[[ -z $(ls -A "$work_test/output") ]]
printf '%s\n' 'PASS: explicit build manifest, path validation and build-only architecture selection'

printf 'clean_build=false\n' >> "$work_test/example.pacscript"
makedebpkg() {
    local output='' report='' is_host=false
    [[ $1 != --annotate ]] || return 0
    while (($#)); do
        case "$1" in
            --output) output=$2; shift ;;
            --report) report=$2; shift ;;
            --host) is_host=true ;;
            --arch) [[ $2 == amd64 ]] || return 1; shift ;;
        esac
        shift
    done
    $is_host && [[ -d $output && $report ]] || return 1
    printf 'pkgname = example\n' > "$report"
    touch "$output/example_host.deb" "$output/unlisted.deb"
    printf '%s\0' "$output/example_host.deb"
}
install_debian_source_recipe "$work_test/example.pacscript" example '' "$work_test/output"
[[ -f $work_test/output/example_host.deb && ! -e $work_test/output/unlisted.deb ]]
printf '%s\n' 'PASS: host builds use the same artifact manifest'

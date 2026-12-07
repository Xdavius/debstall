#!/bin/bash
set -euo pipefail
source "$(dirname -- "${BASH_SOURCE[0]}")/../misc/scripts/source-install.sh"
work_test=$(mktemp -d)
trap 'rm -rf -- "$work_test"' EXIT
printf 'pkgname=example\n' > "$work_test/example.pacscript"
SUDO_USER=builder
PACSTALL_INSTALL=0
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
    if install_debian_source_recipe fake-client "$work_test/example.pacscript" example https://example.invalid/repo "$work_test"; then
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
install_debian_source_recipe fake-client "$work_test/example.pacscript" example https://example.invalid/repo "$work_test" && exit 1
[[ -f $TEST_COPIED/patches/fix.patch ]]
TEST_LIST=$'../escape\n'
rm -f -- "$TEST_BUILT"
install_debian_source_recipe fake-client "$work_test/example.pacscript" example https://example.invalid/repo "$work_test" && exit 1
[[ ! -e $TEST_BUILT ]]
printf '%s\n' 'PASS: optional manifest, download errors and safe sidecar paths'

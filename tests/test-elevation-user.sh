#!/bin/bash
set -euo pipefail
if ((EUID == 0)); then
    printf '%s\n' 'SKIP: run this test as a regular user'
    exit 0
fi
source <(sed -n '/^function elevate() {$/,/^}$/p' "$(dirname -- "${BASH_SOURCE[0]}")/../debstall")
sudo() {
    local argument
    for argument; do
        if [[ $argument == SUDO_USER=* ]]; then
            [[ $argument == "SUDO_USER=$expected_user" ]]
            return
        fi
    done
    return 1
}
PACSTALL_USER=builder
PACSTALL_DEBUG=0
KEEP= NOCHECK= NOSANDBOX= NO_COLOR=
PACSTALL_INSTALL=1
PACSTALL_VERBOSE=true
PACSTALL_SUPPRESS_SOLUTIONS= PACSTALL_BUILD_CORES= PACSTALL_EDITOR=
PACSTALL_DOWNLOADER= PACSTALL_PAYLOAD= PACSTALL_TMPDIR= DISABLE_PROMPTS=
PACSTALL_XTRACELOG= PACSTALL_XTRACEFD= debug= keep= build= nocheck= quiet= nosandbox=
expected_user=builder
(unset SUDO_USER; elevate -IP hello)
(SUDO_USER=; elevate -IP hello)
expected_user=original
(SUDO_USER=original; elevate -IP hello)
printf '%s\n' 'PASS: elevation preserves the initiating build user'

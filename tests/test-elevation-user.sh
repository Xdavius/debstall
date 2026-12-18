#!/bin/bash
set -euo pipefail
if ((EUID == 0)); then
    printf '%s\n' 'SKIP: run this test as a regular user'
    exit 0
fi
source <(sed -n '/^function elevate() {$/,/^}$/p' "$(dirname -- "${BASH_SOURCE[0]}")/../debstall-sh")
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
DEBSTALL_USER=builder
DEBSTALL_DEBUG=0
KEEP= NOCHECK= NOSANDBOX= NO_COLOR=
DEBSTALL_INSTALL=1
DEBSTALL_VERBOSE=true
DEBSTALL_SUPPRESS_SOLUTIONS= DEBSTALL_BUILD_CORES= DEBSTALL_EDITOR=
DEBSTALL_DOWNLOADER= DEBSTALL_PAYLOAD= DEBSTALL_TMPDIR= DISABLE_PROMPTS=
DEBSTALL_XTRACELOG= DEBSTALL_XTRACEFD= debug= keep= build= nocheck= quiet= nosandbox=
expected_user=builder
(unset SUDO_USER; elevate -IP hello)
(SUDO_USER=; elevate -IP hello)
expected_user=original
(SUDO_USER=original; elevate -IP hello)
printf '%s\n' 'PASS: elevation preserves the initiating build user'

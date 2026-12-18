#!/bin/bash
set -euo pipefail
if ((EUID != 0)); then
    printf '%s\n' 'SKIP: root is needed to exercise the client process lock'
    exit 0
fi
client="$(dirname -- "${BASH_SOURCE[0]}")/../debstall-sh"
eval "$(sed -n '/^function lock() {$/,/^}$/p' "$client")"
stacktrace() { :; }
work_test=$(mktemp -d)
trap 'rm -rf -- "$work_test"' EXIT
PACDIR="$work_test/debstall"
SCRIPTDIR="$work_test/share"
unset DEBSTALL_ELEVATED
# The client permits unset positional arguments while checking command flags.
set +u
pidof() { touch "$work_test/queried"; return 0; }
if DEBSTALL_IN_CLEAN_BUILD=1 lock -P -B -Ns -I example; then
    printf '%s\n' 'Isolated build was blocked by the global process lock' >&2
    exit 1
fi
[[ ! -e $work_test/queried ]]
unset DEBSTALL_IN_CLEAN_BUILD
lock -P -B -Ns -I example
[[ -e $work_test/queried ]]
printf '%s\n' 'PASS: isolated build ignores external instances; host still checks the lock'

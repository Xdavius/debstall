#!/bin/bash
set -euo pipefail
worker="$(dirname -- "${BASH_SOURCE[0]}")/../misc/scripts/recipe-session.sh"
source <(sed -n '/^function lock() {$/,/^}$/p' "$worker")
work_test=$(mktemp -d)
trap 'rm -rf -- "$work_test"' EXIT
(
    lock "$work_test/locks"
    if (exec {operation_lock}>&-; flock -n "$work_test/locks/workflow.lock" true); then
        printf '%s\n' 'A second host operation acquired the engine lock' >&2
        exit 1
    fi
)
flock -n "$work_test/locks/workflow.lock" true
printf '%s\n' 'PASS: engine host operations hold and release the workflow lock'

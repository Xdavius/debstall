#!/bin/bash
set -eo pipefail
stacktrace() { :; }
fancy_message() { :; }
source "$(dirname -- "${BASH_SOURCE[0]}")/../misc/scripts/bwrap.sh"
work_test=$(mktemp -d)
trap 'rm -rf -- "$work_test"' EXIT
# Mimic sudo's environment reset without requiring root in this regression test.
sudo() { command env -i PATH="$PATH" "$@"; }
PACDIR="$work_test"
LOGDIR="$work_test/log"
bwrapenv="$work_test/environment"
safeenv="$work_test/metadata"
NOSANDBOX=true
pacname=example
cat > "$bwrapenv" <<'ENV'
package() {
    [[ -n $safeenv ]] || return 1
    printf 'depends=("libc6>=2.36")\n' >> "$safeenv"
}
ENV
bwrap_function package
grep -Fxq 'depends=("libc6>=2.36")' "$safeenv"
printf '%s\n' 'PASS: package functions receive safeenv with sudo environment reset'

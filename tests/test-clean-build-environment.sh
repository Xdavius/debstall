#!/bin/bash
set -eo pipefail
stacktrace() { :; }
fancy_message() { :; }
source "$(dirname -- "${BASH_SOURCE[0]}")/../apps/makedebpkg/scripts/bwrap.sh"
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
mkdir "$work_test/bin"
cat > "$work_test/bin/dpkg-architecture" <<'MOCK'
#!/bin/sh
[ "$1" = -qDEB_HOST_MULTIARCH ] && printf '%s\n' i386-linux-gnu
MOCK
chmod +x "$work_test/bin/dpkg-architecture"
export PATH="$work_test/bin:$PATH"
cat > "$bwrapenv" <<'ENV'
package() {
    [[ -n $safeenv && $libdir == /usr/lib/i386-linux-gnu ]] || return 1
    printf 'depends=("libc6>=2.36")\n' >> "$safeenv"
}
ENV
bwrap_function package
grep -Fxq 'depends=("libc6>=2.36")' "$safeenv"
printf '%s\n' 'PASS: package functions receive safeenv and the native libdir after sudo'

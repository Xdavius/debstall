#!/bin/bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
builder="$root/apps/makedebpkg"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT

make -s -C "$builder" install DESTDIR="$work/stage"
config="$work/stage/etc/makedebpkg.conf"
cmp "$builder/etc/makedebpkg.conf" "$config"
mkdir "$work/work with spaces" "$work/env-work" "$work/bin"
printf '  # Settings\nBUILD_CORES = 3  \nTMPDIR = %s/work with spaces  \nSUITE=bookworm\n' "$work" > "$config"
cp "$config" "$work/original.conf"
make -s -C "$builder" install DESTDIR="$work/stage"
cmp "$config" "$work/original.conf"

recipe="$work/example.pacscript"
printf "debian_source='example.dsc'\n" > "$recipe"
printf 'BUILD_CORES=\$(touch %s/executed)\n' "$work" > "$work/invalid.conf"
if "$root/makedebpkg" --config "$work/invalid.conf" --check "$recipe" 2> "$work/error"; then exit 1; fi
grep -Fq 'BUILD_CORES must be a positive integer' "$work/error"
[[ ! -e $work/executed ]]
if "$root/makedebpkg" --config "$work/missing.conf" --check "$recipe" 2> "$work/error"; then exit 1; fi
grep -Fq 'Cannot read configuration:' "$work/error"

if ((EUID != 0)) && [[ $(uname -m) == x86_64 && -r /etc/ssl/certs/ca-certificates.crt ]]; then
    cat > "$work/bin/mmdebstrap" <<'STUB'
#!/bin/bash
printf '%s\n' "$TMPDIR" "$@" > "$BUILD_CONFIG_PROBE"
STUB
    chmod 755 "$work/bin/mmdebstrap"
    export PATH="$work/bin:$PATH" BUILD_CONFIG_PROBE="$work/probe"
    env -u DEBSTALL_TMPDIR -u TMPDIR -u DEBSTALL_BUILD_CORES \
        "$root/makedebpkg" --config "$config" --arch amd64 --check "$recipe"
    grep -Fxq "$work/work with spaces" "$work/probe"
    grep -Fxq 'bookworm' "$work/probe"
    grep -Fq 'DEBSTALL_BUILD_CORES=3' "$work/probe"

    DEBSTALL_TMPDIR="$work/env-work" DEBSTALL_BUILD_CORES=2 \
        "$root/makedebpkg" --config "$config" --suite trixie --arch amd64 --check "$recipe"
    grep -Fxq "$work/env-work" "$work/probe"
    grep -Fxq 'trixie' "$work/probe"
    grep -Fq 'DEBSTALL_BUILD_CORES=2' "$work/probe"
fi
printf '%s\n' 'PASS: staged defaults, configuration preserved, literal parsing and overrides'

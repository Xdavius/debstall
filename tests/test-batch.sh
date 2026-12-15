#!/bin/bash
set -euo pipefail
if ((EUID == 0)); then
    printf '%s\n' 'SKIP: batch builds require an unprivileged user'
    exit 0
fi
root=$(cd -- "${BASH_SOURCE[0]%/*}/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/bin" "$work/first" "$work/second" "$work/output"
for name in first second; do
    cat > "$work/$name/$name.pacscript" <<RECIPE
pkgname=$name
pkgver=1.0
pkgrel=1
arch=(amd64)
package() { mkdir -p "\$pkgdir/usr/share/$name"; }
RECIPE
    printf '%s\n' "$work/$name/$name.pacscript" >> "$work/manifest"
done
cat > "$work/bin/mmdebstrap" <<'MOCK'
#!/bin/bash
set -euo pipefail
printf '%s\n' called >> "$FIXTURE/calls"
[[ " $* " == *' --architectures=amd64 '* ]]
# Inspect the actual prepared jobs before emulating chroot output.
mapfile -t sessions < <(find "$DEBSTALL_TMPDIR" -type d -path '*/session')
[[ ${#sessions[@]} == 1 ]]
session=${sessions[0]}
[[ $(cat "$session/count") == 2 ]]
for job in 1 2; do
    [[ -s $session/$job/job && -f $session/$job/run ]]
    mkdir -p "${session%/session}/session-output/$job"
    printf '%s\n' fixture > "${session%/session}/session-output/$job/probe-$job.deb"
done
MOCK
chmod +x "$work/bin/mmdebstrap"
export PATH="$work/bin:$PATH" FIXTURE="$work" DEBSTALL_TMPDIR="$work"
"$root/makedebpkg" --batch "$work/manifest" --suite trixie --arch amd64 --output "$work/output" --print0 > "$work/artifacts"
[[ $(wc -l < "$work/calls") == 1 ]]
[[ -f $work/output/1/probe-1.deb && -f $work/output/2/probe-2.deb ]]
[[ $(tr -cd '\000' < "$work/artifacts" | wc -c) == 2 ]]
printf '%s\n' 'PASS: two prepared recipes, one bootstrap, isolated job outputs and NUL artifact manifest'

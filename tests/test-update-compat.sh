#!/bin/bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/bin"
export UPDATE_PROBE="$work/probe" UPDATE_REQUEST="$work/request"
cat > "$work/bin/curl" <<'STUB'
#!/bin/bash
set -euo pipefail
[[ ${FAIL_DOWNLOAD:-0} == 0 ]] || exit 22
[[ $1 == -fsSL && $2 == -o && $4 == -- ]]
printf '%s\n' "$5" > "$UPDATE_REQUEST"
cat > "$3" <<'INSTALLER'
#!/bin/bash
printf '%s\n' "$@" > "$UPDATE_PROBE"
INSTALLER
STUB
chmod +x "$work/bin/curl"
export PATH="$work/bin:$PATH"

# The old client downloads and sources this exact legacy path.
for updater in misc/scripts/update.sh apps/debstall-sh/scripts/update.sh; do
    env -u GIT_USER UPDATE_URL=https://raw.githubusercontent.com/Xdavius/debstall/main \
        USERNAME=Xdavius/debstall BRANCH=main bash -c 'source "$1"' _ "$root/$updater"
    printf '%s\n' --update https://raw.githubusercontent.com/Xdavius/debstall/main \
        'Xdavius/debstall main' > "$work/expected"
    cmp "$work/expected" "$UPDATE_PROBE"
    [[ $(cat "$UPDATE_REQUEST") == https://raw.githubusercontent.com/Xdavius/debstall/main/install.sh ]]
    rm "$UPDATE_PROBE"
    if env -u GIT_USER FAIL_DOWNLOAD=1 bash -c 'source "$1"' _ "$root/$updater"; then
        printf 'FAIL: download failure was ignored\n' >&2
        exit 1
    fi
    [[ ! -e $UPDATE_PROBE ]]
done
printf '%s\n' 'PASS: legacy and current updaters invoke the installer and stop on download errors'

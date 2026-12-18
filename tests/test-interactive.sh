#!/bin/bash
set -euo pipefail
scripts=$(cd -- "${BASH_SOURCE[0]%/*}/../apps/debstall-sh/scripts" && pwd)
if [[ ! -x /usr/lib/apt/apt-helper ]]; then
    printf '%s\n' 'SKIP: Debian apt-helper is needed for candidate fixtures'
    exit 0
fi
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/bin" "$work/query"
cat > "$work/Packages" <<'PACKAGES'
Package: demo-bin
Source: demo-source (2.0-1)
Version: 2.0-1
Architecture: amd64
Filename: pool/demo-bin.deb
SHA256: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa

PACKAGES
cat > "$work/bin/apt-get" <<'MOCK'
#!/bin/bash
[[ $1 == indextargets ]] || exit 1
printf '%s|Debian|trixie|main|amd64|yes|https://example.org/\n' "$FIXTURE/Packages"
printf '%s|Debian Backports|trixie-backports|main|amd64|yes|https://backports.example.org/\n' "$FIXTURE/Packages"
MOCK
cat > "$work/bin/apt-cache" <<'MOCK'
#!/bin/bash
cat <<'POLICY'
demo-bin:
  Installed: (none)
  Candidate: 2.0-1
  Version table:
     2.0-1 500
POLICY
MOCK
chmod +x "$work/bin/"*
export PATH="$work/bin:$PATH" FIXTURE="$work"
source "$scripts/candidates.sh"
candidate_apt demo-source "$work/results" "$work/query"
[[ $(wc -l < "$work/results") == 2 ]]
awk -F'|' '$8=="trixie" && $13=="https://example.org/pool/demo-bin.deb" {stable=1} $8=="trixie-backports" && $13=="https://backports.example.org/pool/demo-bin.deb" {backports=1} NF!=18 {bad=1} END {exit !(stable && backports && !bad)}' "$work/results"
: > "$work/catalogs"
bash "$scripts/interactive.sh" --catalog-list "$work/catalogs" --dry-run --select 1 demo-source > "$work/menu"
grep -q 'Selected packages' "$work/menu"
status=0
bash "$scripts/interactive.sh" --catalog-list "$work/catalogs" --dry-run --select 1-2 demo-source > "$work/conflict" 2>&1 || status=$?
[[ $status == 2 ]]
grep -q 'Choose one provider/version' "$work/conflict"
status=0
bash "$scripts/interactive.sh" --catalog-list "$work/catalogs" --dry-run --select 3 demo-source > /dev/null 2>&1 || status=$?
[[ $status == 2 ]]
printf '%s\n' 'PASS: repository provenance, multiple selection, conflicts and invalid ranges'
status=0
bash "$scripts/interactive.sh" --catalog-list "$work/catalogs" --dry-run --select 999999999999999999999999 demo-source > /dev/null 2>&1 || status=$?
[[ $status == 2 ]]
bash "$scripts/interactive.sh" --catalog-list "$work/catalogs" --yes --select '' demo-source > /dev/null
printf '%s\n' 'PASS: empty explicit selection and oversized numeric input'

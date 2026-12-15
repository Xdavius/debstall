#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
source "${BASH_SOURCE[0]%/*}/candidates.sh"
query=${1:?Specify a search term}
shift
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
printf '%s\n' "$@" > "$work/catalogs"
failed=0
candidate_discover "$query" "$work/catalogs" "$work" || failed=1
if [[ -s $work/results ]]; then
    printf 'kind\tpackage\tsource\trecipe\tversion\tarchitecture\torigin\tsuite\n'
    awk -F'|' 'BEGIN {OFS="\t"} {for(i=1;i<=8;i++) if($i=="") $i="-"; print $1,$2,$3,$4,$5,$6,$7,$8}' "$work/results"
else
    exit "$((failed ? 2 : 1))"
fi
exit "$((failed ? 2 : 0))"

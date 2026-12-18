#!/bin/bash
set -euo pipefail
scripts=$(cd -- "${BASH_SOURCE[0]%/*}/../apps/debstall-sh/scripts" && pwd)
source "$scripts/candidates.sh"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/catalog"
cat > "$work/catalog/candidates.index" <<'INDEX'
demo|recipe|demo-source|sid|all|amd64,i386|2.0-1|Demo package|demo.debscript|true|false|demo-lib;demo-data~all
INDEX
candidate_recipes demo-source "file://$work/catalog" "$work/catalog/candidates.index" "$work/results"
[[ $(wc -l < "$work/results") == 3 ]]
awk -F'|' '$2=="demo-lib" && $6=="amd64" {native=1} $2=="demo-lib" && $6=="i386" {foreign=1} $2=="demo-data" && $6=="all" {data=1} NF!=18 {bad=1} END {exit !(native && foreign && data && !bad)}' "$work/results"
printf '%s\n' 'PASS: declarative source search, split outputs and architectures'
cat > "$work/catalog/srclist" <<'INDEX'
pkgbase = renamed-bin
    pkgver = 3.0
    pkgrel = 2
    gives = renamed
    arch = amd64
pkgname = renamed-bin
---
pkgbase = split
    pkgver = 1.0
    arch = amd64
    arch = i386
pkgname = split-lib
pkgname = split-data
    arch = all
INDEX
candidate_legacy_index < "$work/catalog/srclist" > "$work/legacy"
candidate_recipes renamed "file://$work/catalog" "$work/legacy" "$work/renamed"
grep -q '^recipe|renamed||renamed-bin|3.0-pacstall2|amd64|' "$work/renamed"
candidate_recipes split-data "file://$work/catalog" "$work/legacy" "$work/data"
grep -q '^recipe|split-data||split|1.0-pacstall1|all|' "$work/data"
printf '%s\n' 'PASS: legacy catalog aliases and split architecture overrides'

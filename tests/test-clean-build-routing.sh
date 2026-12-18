#!/bin/bash
set -euo pipefail
source "$(dirname -- "${BASH_SOURCE[0]}")/../apps/debstall-sh/scripts/source-install.sh"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
for declaration in 'clean_build=true' 'clean_build=true # isolated' 'debian_source="example.dsc"' 'pkgname=example' '# clean_build=false' 'clean_build=falsehood'; do
    printf '%s\n' "$declaration" > "$work/recipe.pacscript"
    unset DEBSTALL_IN_CLEAN_BUILD
    recipe_uses_clean_build "$work/recipe.pacscript"
    if DEBSTALL_IN_CLEAN_BUILD=1 recipe_uses_clean_build "$work/recipe.pacscript"; then
        printf 'Nested clean build was requested: %s\n' "$declaration" >&2
        exit 1
    fi
done
for declaration in 'clean_build=false' 'clean_build="false"' "clean_build='false'" 'clean_build=false # use the host'; do
    printf '%s\n' "$declaration" > "$work/recipe.pacscript"
    if recipe_uses_clean_build "$work/recipe.pacscript"; then
        printf 'Opted-out recipe was routed to a clean build: %s\n' "$declaration" >&2
        exit 1
    fi
done
unset DEBSTALL_IN_CLEAN_BUILD
: > "$work/recipe.pacscript"
recipe_uses_clean_build "$work/recipe.pacscript"
if recipe_uses_clean_build "$work/missing.pacscript"; then
    printf '%s\n' 'Missing recipe was accepted' >&2
    exit 1
fi
printf '%s\n' 'PASS: clean builds by default, explicit opt-out and nested-build prevention'

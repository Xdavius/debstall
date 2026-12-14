#!/bin/bash
set -euo pipefail
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
source "$root/apps/makedebpkg/lib/debscript.sh"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/recipe" "$work/bin" "$work/tmp"
recipe="$work/recipe/example.debscript"
touch "$work/recipe/example.dsc" "$work/recipe/first # patch.patch"
cat > "$recipe" <<'RECIPE'
pkgbase = "example-suite"
pkgdesc = "Example library\nLong description.\n\nAnother paragraph."
url = "https://example.invalid"
license = ["MIT"]
maintainer = ["Example Maintainer <maintainer@example.invalid>"]
repology = ["project: example"]
source = 'example.dsc' # local source
arch = [
    "amd64", # native
    'i386',
]
target = "trixie"
debian_backports = true
patches = ["first # patch.patch"]
pkgname = ["example", "example-tools"]
makedepends = ["debhelper-compat (= 13)", "pkg-config | pkgconf"]
depends = ["libc6>=2.36", "libgcc-s1:amd64"]
provides = ["example-api=1.0"]
conflicts = ["example-legacy<2.0"]
RECIPE
read_debscript "$recipe"
[[ $debscript_pkgbase == example-suite && ${debian_runtime[*]} == 'example example-tools' ]]
[[ $debscript_source == example.dsc && $debscript_target == trixie && $debian_backports == true ]]
[[ ${debscript_arch[*]} == 'amd64 i386' && ${debian_source_patches[0]} == 'first # patch.patch' ]]
[[ ${makedepends[0]} == 'debhelper-compat (= 13)' && ${depends[1]} == 'libgcc-s1:amd64' ]]
[[ $url == https://example.invalid && ${license[0]} == MIT && ${provides[0]} == example-api=1.0 ]]
"$root/makedebpkg" --validate "$recipe"
if "$root/makedebpkg" --check --suite sid "$recipe" 2> "$work/error"; then exit 1; fi
grep -Fq 'conflicts with the recipe target' "$work/error"
if "$root/makedebpkg" --check --arch arm64 "$recipe" 2> "$work/error"; then exit 1; fi
grep -Fq 'Architecture is excluded' "$work/error"

for invalid in 'debian_backports = "true"' 'unknown = "value"' 'source = "other.dsc"' \
    'pkgname = "Bad Name"' 'pkgname = ["one", "two"]' 'pkgname = "../escape"' 'pkgname = ""' \
    'pkgbase = "Bad Name"' 'maintainer = ["missing email"]' 'url = "bad url"' \
    'arch = ["arm64"]' 'arch = []' 'pkgname = []' 'branch = "master"' \
    'patches = ["../escape.patch"]' 'patches = ["missing.patch"]' \
    'pkgname = ["one" "two"]' 'backports = true garbage' 'pkgname = ["one", "one"]' \
    'depends = ["--allow-unauthenticated"]' 'makedepends = ["foo; touch /tmp/executed"]' \
    'makedepends = "gcc"' 'depends = ["libc6 (>= 2.36)", "libc6 (>= 2.36)"]'; do
    printf 'source = "example.dsc"\n%s\n' "$invalid" > "$work/recipe/invalid.debscript"
    if "$root/makedebpkg" --validate "$work/recipe/invalid.debscript" > /dev/null 2> "$work/error"; then
        printf 'Accepted invalid recipe: %s\n' "$invalid" >&2
        exit 1
    fi
done

# A shell expression in a quoted source URL must remain literal after staging.
printf 'source = '\''https://example.invalid/$(touch %s/executed)/example.dsc'\''\n' "$work" > "$work/recipe/quoted.debscript"
read_debscript "$work/recipe/quoted.debscript"
[[ $debscript_pkgbase == quoted ]]
original_source="$debscript_source"
write_debscript_recipe > "$work/normalized"
target_arch=amd64
source "$work/normalized"
[[ $pkgname == quoted && $debscript_source == "$original_source" && ! -e $work/executed ]]

cat > "$work/recipe/git.debscript" <<'RECIPE'
source = "https://example.invalid/module.git"
from = "git"
branch = "master"
type = "dkms"
dkms_name = "module"
dkms_config = "configs/dkms.conf"
dkms_sources = ["Makefile", "driver"]
local_files = ["example.dsc:/usr/lib/firmware/test.bin"]
RECIPE
"$root/makedebpkg" --validate "$work/recipe/git.debscript"
read_debscript "$work/recipe/git.debscript"
write_debscript_recipe > "$work/git.normalized"
source "$work/git.normalized"
[[ $debscript_from == git && $debscript_branch == master && $debscript_type == dkms ]]
[[ $debscript_dkms_name == module && $debscript_dkms_config == configs/dkms.conf ]]
[[ ${debscript_local_files[0]} == example.dsc:/usr/lib/firmware/test.bin && ${debscript_dkms_sources[1]} == driver ]]
for invalid in 'dkms_sources = ["../escape"]' 'dkms_config = "../escape"' \
    'local_files = ["missing.bin:/usr/lib/firmware/test.bin"]' \
    'local_files = ["example.dsc:/usr/lib/../escape"]' \
    'files = ["../escape:/etc/test.conf"]' 'files = ["test.conf:/DEBIAN/control"]'; do
    printf 'source = "https://example.invalid/module.git"\nfrom = "git"\ntype = "dkms"\n%s\n' "$invalid" > "$work/recipe/invalid.debscript"
    if "$root/makedebpkg" --validate "$work/recipe/invalid.debscript" > /dev/null 2> "$work/error"; then
        printf 'Accepted invalid DKMS recipe: %s\n' "$invalid" >&2
        exit 1
    fi
done

# Exercise the real entry point, staging and metadata export with a fake chroot.
if ((EUID != 0)) && [[ $(uname -m) == x86_64 ]]; then
    cat > "$work/bin/mmdebstrap" <<'STUB'
#!/bin/bash
set -euo pipefail
[[ " $* " == *' debian-source metadata trixie '* ]]
for stage in "$TMPDIR"/makedebpkg.*; do
    [[ -f $stage/debstall-input/debian-source.sh ]]
    bash -n "$stage/debstall-input/run"
    source "$stage/debstall-input/recipe/example.debscript"
    [[ $pkgbase == example-suite && ${debian_runtime[*]} == 'example example-tools' ]]
    [[ ${pkgname[*]} == 'example example-tools' && ${repology[0]} == 'project: example' ]]
    [[ ${depends[0]} == 'libc6>=2.36' && ${maintainer[0]} == 'Example Maintainer <maintainer@example.invalid>' ]]
    [[ $debscript_source == example.dsc && $debian_backports == true ]]
    [[ ${debian_source_patches[0]} == 'first # patch.patch' ]]
    [[ -f $stage/debstall-input/recipe/example.dsc ]]
    mkdir "$stage/debstall-output"
    printf 'pkgbase = %s\ndebian_version = 1.0-1\n' "$pkgbase" > "$stage/debstall-output/.SRCINFO"
done
STUB
    chmod +x "$work/bin/mmdebstrap"
    : > "$work/config"
    PATH="$work/bin:$PATH" DEBSTALL_TMPDIR="$work/tmp" \
        "$root/makedebpkg" --config "$work/config" --srcinfo "$recipe" > "$work/srcinfo"
    grep -Fxq 'debian_version = 1.0-1' "$work/srcinfo"
    grep -Fxq 'pkgbase = example-suite' "$work/srcinfo"
    [[ ! -e $work/tmp/makedebpkg.* ]]
fi
printf '%s\n' 'PASS: Bash debscript validation, literal values, staging, target/architecture checks and metadata routing'

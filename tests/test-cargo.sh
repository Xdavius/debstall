#!/bin/bash
set -euo pipefail
root=$(cd -- "${BASH_SOURCE[0]%/*}/.." && pwd)
source "$root/apps/makedebpkg/lib/debscript.sh"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/recipe" "$work/upstream/src" "$work/build"
printf 'SUBSYSTEM=="usb", TAG+="uaccess"\n' > "$work/recipe/example.rules"
cat > "$work/recipe/example.debscript" <<'RECIPE'
pkgname = "example-cargo"
source = "https://example.invalid/example.git"
from = "git"
tag = "v1.2.3"
buildsystem = "cargo"
target = "trixie"
arch = ["amd64"]
local_files = ["example.rules:/usr/lib/udev/rules.d/example.rules"]
RECIPE
read_debscript "$work/recipe/example.debscript"
write_debscript_recipe > "$work/normalized"
source "$work/normalized"
[[ $debscript_tag == v1.2.3 && $debscript_buildsystem == cargo && $debscript_sourcedir == . ]]
for invalid in 'branch = "main"' 'sourcedir = "../escape"' 'buildsystem = "shell"' 'tag = "bad..ref"'; do
    grep -v '^buildsystem\|^tag' "$work/recipe/example.debscript" > "$work/recipe/bad.debscript"
    if [[ $invalid == 'branch = "main"' ]]; then printf 'tag = "v1.2.3"\n' >> "$work/recipe/bad.debscript"; fi
    printf '%s\n' "$invalid" >> "$work/recipe/bad.debscript"
    if read_debscript "$work/recipe/bad.debscript" 2>/dev/null; then exit 1; fi
done
printf '%s\n' 'PASS: Cargo debscript validation, Git tags and safe local file mappings'
if ! command -v dpkg >/dev/null; then
    printf '%s\n' 'SKIP: Debian tools are needed for Cargo packaging checks'
    exit 0
fi
cat > "$work/upstream/Cargo.toml" <<'CARGO'
[package]
name = "example"
version = "1.2.3"
edition = "2021"
CARGO
printf 'version = 3\n\n[[package]]\nname = "example"\nversion = "1.2.3"\n' > "$work/upstream/Cargo.lock"
printf 'fn main() { println!("cargo fixture"); }\n' > "$work/upstream/src/main.rs"
git -C "$work/upstream" init -q
git -C "$work/upstream" add .
git -C "$work/upstream" -c user.name=Test -c user.email=test@example.invalid commit -qm fixture
git -C "$work/upstream" tag v1.2.3
source "$root/apps/makedebpkg/lib/git-source.sh"
source "$root/apps/makedebpkg/lib/cargo.sh"
source "$root/apps/makedebpkg/lib/debian-source.sh"
runuser() { [[ $1 == -u && $2 == nobody && $3 == -- ]]; shift 3; "$@"; }
chown() { :; }
read_debscript "$work/recipe/example.debscript"
debscript_source="$work/upstream"
recipe_dir="$work/recipe"
target_suite=trixie
apt_options=()
cd "$work/build"
prepare_git_source
[[ $git_version == 1.2.3-debstall1 ]]
pkgname=(example-cargo)
pkgbase=example-cargo
generate_cargo_source
append_debscript_dependencies
grep -Fxq 'Depends: ${shlibs:Depends}, ${misc:Depends}' source/debian/control
grep -q 'cargo build --release --frozen --bins' source/debian/rules
grep -q 'cargo test --release --frozen' source/debian/rules
grep -q 'cargo install .*--locked --offline --no-track --bins' source/debian/rules
[[ " ${makedepends[*]} " == *' cargo '* && " ${makedepends[*]} " == *' rustc '* ]]
make -s -C source -f debian/rules override_dh_install
cmp "$work/recipe/example.rules" source/debian/example-cargo/usr/lib/udev/rules.d/example.rules
printf '%s\n' 'PASS: pinned Git version, generated Debian Cargo rules and companion file installation'

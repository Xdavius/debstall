#!/bin/bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
source "$root/misc/scripts/package-groups.sh"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
export METADIR="$work/metadata" SCRIPTDIR="$root" LC_ALL=C
export DEBSTALL_PLAN_FIXTURES="$work"
mkdir -p "$METADIR" "$work/bin"
export PATH="$work/bin:$PATH"

cat > "$work/bin/dpkg-query" <<'SH'
#!/bin/bash
if [[ $* == *'${source:Package}'* ]]; then
    case "${@: -1}" in
        render-bin:amd64) printf 'render-source' ;;
        render-dep:amd64) printf 'render-dependency' ;;
        *) exit 1 ;;
    esac
    exit 0
fi
cat "$DEBSTALL_PLAN_FIXTURES/dpkg"
SH
cat > "$work/bin/dpkg" <<'SH'
#!/bin/bash
if [[ $1 == --print-architecture ]]; then
    printf 'amd64\n'
    exit
fi
[[ $1 == --compare-versions ]] || exit 2
if [[ $2 == "$4" ]]; then
    [[ $3 != lt ]]
else
    first="$(printf '%s\n' "$2" "$4" | sort -V | head -n1)"
    case $3 in lt|le) [[ $first == "$2" ]] ;; ge) [[ $first == "$4" ]] ;; *) exit 2 ;; esac
fi
SH
cat > "$work/bin/apt-get" <<'SH'
#!/bin/bash
[[ $1 == -s ]] || exit 2
printf '%s\n' "$*" >> "$DEBSTALL_PLAN_FIXTURES/actions"
cat "$DEBSTALL_PLAN_FIXTURES/preview"
SH
chmod +x "$work/bin/"*
for name in driver-repo tool tool-dev saved; do
    case $name in
        tool-dev) version=1.0-pacstall1; base=tool ;;
        saved) version=1.0-pacstall1; base=saved ;;
        *) version=1.0-pacstall1; base=$name ;;
    esac
    printf '_name="%s"\n_pkgbase="%s"\n_version="%s"\n' "$name" "$base" "$version" > "$METADIR/$name"
    printf '%s\tamd64\t%s\tinstalled\n' "$name" "$version" >> "$work/dpkg"
done
printf 'tool\ti386\t1.0-pacstall1\tinstalled\n' >> "$work/dpkg"
printf '_upgrade="false"\n' >> "$METADIR/saved"
printf '_debian_source_group="true"\n' >> "$METADIR/tool"
printf '_remoterepo="file://%s/official"\n' "$work" >> "$METADIR/driver-repo"
printf 'Remv tool:amd64 [1.0-pacstall1]\nRemv tool:i386 [1.0-pacstall1]\n' > "$work/preview"
for provider in official alternative; do
    for name in driver-repo tool saved; do
        directory="$work/$provider/packages/$name"
        mkdir -p "$directory"
        version=2.0
        if [[ $provider == official && $name == driver-repo ]]; then version=1.0; fi
        printf 'pkgbase = %s\n\tpkgver = %s\n\tpkgrel = 1\n\tcompatible = debian:trixie\n\tarch = amd64\n\npkgname = %s\n' \
            "$name" "$version" "$name" > "$directory/.SRCINFO"
    done
done
sed -i '/arch = amd64/a\    arch = i386' "$work/alternative/packages/tool/.SRCINFO"

DISABLE_PROMPTS=yes
fancy_message() { shift; printf "$1\n" "${@:2}"; }
python3() {
    if [[ ${2:-} == */planning_adapter.py && $3 == simulate ]]; then
        command python3 -B -c '
import runpy, subprocess, sys
from pathlib import Path
from unittest.mock import patch
sys.path.insert(0, str(Path(sys.argv[1]).resolve().parents[1]))
sys.argv = sys.argv[1:]
with patch("libdebstall.planning.preview_apt", lambda args: subprocess.check_output(["apt-get", "-s", *args], text=True)):
    runpy.run_path(sys.argv[0], run_name="__main__")
' "${@:2}"
    else
        command python3 "$@"
    fi
}
package_group_remove tool 0 1 > "$work/remove"
grep -Fxq 'Remv tool:i386 [1.0-pacstall1]' "$work/remove"
grep -Fxq -- '-s remove tool:amd64 tool:i386 tool-dev:amd64' "$work/actions"
printf 'Remv unrelated [3.0]\n' > "$work/preview"
if package_group_remove tool 0 1 > "$work/remove" 2> "$work/error"; then exit 1; fi
grep -Fq 'APT would remove unrelated' "$work/error"
[[ -f $METADIR/tool && -f $METADIR/tool-dev ]]

printf 'pkgname=local\n' > "$work/local.pacscript"
PYTHONPATH="$root" python3 -B - "$work" <<'PY'
from pathlib import Path
import subprocess
import sys
from unittest.mock import patch
from libdebstall.planning import RepositoryPackage, plan_install, plan_remove, plan_repository_install
from libdebstall.updates import HostTarget, candidate_is_current, plan_upgrade

work = Path(sys.argv[1])
metadata = work / "metadata"
patch("libdebstall.planning.preview_apt",
      lambda args: subprocess.check_output(["apt-get", "-s", *args], text=True)).start()
host = HostTarget("amd64", "x86_64", "debian:trixie", "13")
catalogs = [(work / provider).as_uri() for provider in ("official", "alternative", "missing")]
plan = plan_upgrade(metadata, catalogs, host)
assert len(plan.repositories) == 1
assert plan.repositories[0].version == "1.0-debstall1"
assert plan.repositories[0].catalog == catalogs[0]
assert {candidate.package for candidate in plan.recipes} == {"tool", "tool-dev"}
assert all(candidate.catalog == catalogs[1] for candidate in plan.recipes)
assert any(issue.reason == "incompatible_architecture" for issue in plan.issues)
assert any(issue.reason == "catalog_unavailable" for issue in plan.issues)
assert not plan_upgrade(metadata, catalogs, host, phase="repositories").recipes
assert candidate_is_current(catalogs[1], "tool", "2.0-pacstall1", host, ("amd64", "i386"))
assert not candidate_is_current(catalogs[1], "tool", "1.0-pacstall1", host, ("amd64", "i386"))
assert not candidate_is_current(catalogs[0], "tool", "2.0-pacstall1", host, ("amd64", "i386"))

for name, version in (("render-bin", "1.0-1~bpo13+1"), ("render-dep", "0.9-1")):
    (metadata / name).write_text(
        f'_name="{name}"\n_pkgbase="render"\n_version="{version}"\n_debian_source_group="true"\n'
    )
    with (work / "dpkg").open("a") as installed:
        installed.write(f"{name}\tamd64\t{version}\tinstalled\n")
catalog = work / "official" / "packages" / "render"
catalog.mkdir()
manifest = catalog / ".SRCINFO"
fields = "pkgbase = render\npkgver = 1.0\npkgrel = 2\narch = amd64\n"
manifest.write_text(fields + "pkgname = render\n")
plan = plan_upgrade(metadata, catalogs[:1], host)
assert any(issue.recipe == "render" and issue.reason == "debian_source_version_unknown" for issue in plan.issues)
assert not any(item.recipe == "render" for item in plan.recipes)
manifest.write_text(fields + "debian_version = 1.0-1~bpo13+2\ndebian_source_package = render-source\npkgname = render\n")
plan = plan_upgrade(metadata, catalogs[:1], host)
assert [(item.package, item.version) for item in plan.recipes if item.recipe == "render"] == [
    ("render-bin", "1.0-1~bpo13+2"),
]
assert candidate_is_current(catalogs[0], "render", "1.0-1~bpo13+2", host, ("amd64",))


removal = plan_remove(metadata, "tool")
assert removal.unexpected_removal == "unrelated"
assert removal.arguments == ("remove", "tool:amd64", "tool:i386", "tool-dev:amd64")
with patch("libdebstall.planning.distribution_versions", return_value=("tool:amd64=1.0", "tool:i386=1.0")):
    restore = plan_remove(metadata, "tool", restore=True)
assert restore.unexpected_removal == "unrelated"
assert restore.arguments == ("--allow-downgrades", "--no-remove", "install", "tool:amd64=1.0", "tool:i386=1.0")

origin = "https://example.invalid/debian"
packages = (RepositoryPackage("driver", "2.0", "amd64", origin),)
repo_plan = plan_repository_install(packages, ["driver"], metadata_dir=metadata,
                                    recipe="driver-repo", origin=origin)
assert repo_plan.arguments[-1] == "driver:amd64=2.0"
assert repo_plan.unexpected_removal == "unrelated"
try:
    plan_repository_install(packages, ["driver"], metadata_dir=metadata,
                            recipe="driver-repo", origin="https://elsewhere.invalid")
except LookupError:
    pass
else:
    raise AssertionError("Package from another origin accepted")

recipe = work / "local.pacscript"
build = plan_install(recipe, "local", native="amd64", suite="trixie", build_only=True,
                     requested=["i386"])
assert build.architectures == ("amd64", "i386")
install = plan_install(recipe, "local", native="amd64", suite="trixie", build_only=False)
assert install.architectures == ("amd64",)
assert not install.optional_architectures
assert install.digest == build.digest
recipe.write_text("pkgname=local\narch=('amd64')\n")
native_only = plan_install(recipe, "local", native="amd64", suite="trixie", build_only=True)
assert not native_only.optional_architectures and native_only.digest != build.digest

PY

rows="$(python3 -IB "$root/libdebstall/planning_adapter.py" upgrade recipes "$METADIR" amd64 x86_64 debian:trixie 13 '' '' "file://$work/alternative")"
grep -Fq $'recipe\ttool\ttool-dev\t1.0-pacstall1\t2.0-pacstall1' <<< "$rows"
# Exercise the Bash coordinator in list-only mode with system tools mocked.
mkdir -p "$work/share/scripts" "$work/share/repo"
for script in manage-repo upgrade repo-upgrade; do
    ln -s "$root/misc/scripts/$script.sh" "$work/share/scripts/$script.sh"
done
ln -s "$root/libdebstall" "$work/share/libdebstall"
touch "$work/share/scripts/"{dep-tree,srcinfo}.sh
cat > "$work/share/scripts/fetch-sources.sh" <<'SH'
set_distro() {
    if [[ $* == *number ]]; then printf '13\n'; else printf 'debian:trixie\n'; fi
}
SH
printf 'file://%s/official\nfile://%s/alternative\n' "$work" "$work" > "$work/share/repo/debstallrepo"
rm -f -- "$work/actions"
SCRIPTDIR="$work/share" LIST_ONLY=true bash -c '
    stacktrace() { :; }
    fancy_message() { shift; printf "$1\n" "${@:2}"; }
    apt_update() { exit 3; }
    apt_package_transaction() {
        [[ $* == "preview upgrade" ]] || exit 5
        printf "%s\n" "Inst native-tool [1.0] (2.0 Debian:stable [amd64])"
    }
    sudo() { exit 4; }
    source "$SCRIPTDIR/scripts/upgrade.sh"
' > "$work/list"
grep -Fq 'driver-repo can be upgraded from 1.0-pacstall1 to 1.0-debstall1' "$work/list"
grep -Fq '2.0-pacstall1' "$work/list"
grep -Fq 'Inst native-tool [1.0]' "$work/list"
[[ ! -e $work/actions ]]
printf '%s\n' 'PASS: shared read-only update, install and APT transaction plans'

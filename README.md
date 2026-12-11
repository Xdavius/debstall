# Debstall

Debstall is Xdavius’s Debian-oriented fork of [Pacstall](https://github.com/pacstall/pacstall).
It uses the Pacstall recipe format and keeps its own configuration and package
metadata. It can be installed alongside upstream Pacstall.

## Install on Debian 13

Run these commands in a **Debian** terminal. If you use an Arch Linux Distrobox
on a Debian host, open a terminal on the Debian host for the installation.
Use the `main` branch for both Debstall and its recipe repository.

```sh
sudo apt-get update
sudo apt-get install -y curl ca-certificates
curl -fL https://raw.githubusercontent.com/Xdavius/debstall/main/install.sh -o install-debstall.sh
sudo bash install-debstall.sh
debstall -V
debstall -S mesa
```

A fresh installation adds [Debstall Recipes](https://github.com/Xdavius/debstall-recipes).
If you already had a recipe list, the installer preserves it. To add Debstall
Recipes to that list, run:

```sh
debstall -A https://raw.githubusercontent.com/Xdavius/debstall-recipes/main
```

To install the code from a checkout you are developing, run `sudo bash ./install.sh`
from its root. The standalone script downloaded above fetches the published client
from GitHub. From an installed client, `debstall -U .` applies your local checkout,
and `debstall -U` follows the configured update channel (`main` by default).

From the client checkout, you can test the normal installation path with the
small `zlib-probe` recipe checked into this repository:

```sh
debstall -IP ./tests/fixtures/zlib-probe/zlib-probe.pacscript
debstall -L
debstall -R zlib-probe
```

## Installed recipes and distribution versions

In a terminal, `debstall -L` groups installed binaries by recipe. Use
`debstall -L --groups` to get that view when redirecting output. Plain `-L`
continues to print the flat list of metadata names for scripts.

```sh
debstall -R mesa --dry-run            # Preview removing the recipe's binaries
debstall -R mesa --restore --dry-run  # Preview switching them back to Debian
debstall -R mesa --restore            # Apply the switch after reviewing APT's plan
```

Interactive removal offers restoration for a split recipe when distribution
versions are available. For restoration, install `python3-apt` and ensure
APT has current indexes for your Debian or Ubuntu release. Debstall restores
all members of a recipe together. If any member lacks a distribution version
or the transaction requires removing another package, it stops. The restore
uses the current distribution archives, not a snapshot of the versions that
were installed before Debstall. APT uses its normal version selection for
new Debstall installs. Existing Debstall pins can still affect APT until the
associated packages are replaced or restored, or the preferences are removed.

## Clean builds

Clean builds use `/tmp` by default, which may be a tmpfs. For larger builds,
a recipe can set `clean_build_on_disk=true` to use `/var/tmp` for its chroot
and staging files. Users can choose another location with `PACSTALL_TMPDIR`.
A direct `--clean-build` also accepts `TMPDIR` when `PACSTALL_TMPDIR` is
unset. The chosen directory must be writable and accessible to mmdebstrap's
user namespace.

Build a local pacscript in a fresh Debian chroot from an x86-64 Linux system.
The installer adds the clean-build dependencies. If you are testing from a
checkout without installing the client, install them with
`sudo apt-get install mmdebstrap uidmap arch-test ca-certificates debian-archive-keyring`.
Build as a regular user with user namespaces and subordinate UID/GID ranges
enabled. From a Debstall checkout, try the included smoke recipe:

```sh
./debstall --clean-build --suite trixie --arch amd64 --output ./debs \
  ./tests/fixtures/zlib-probe/zlib-probe.pacscript
```

Use `--arch i386` to try the same recipe for 32-bit Debian. The recipe and
its sibling files are copied into the chroot, which uses Debian `main` for APT
and does not import the host's sources. The client runs its normal build and
`check()` phases and simulates installing the results with APT. The output
must have the requested architecture (or `all`) and existing files are not
replaced. This is a build environment for **trusted local recipes**. If the
target suite lacks a build dependency for `i386`, the build fails in the chroot.

Recipes use a clean chroot by default with `debstall -I <recipe>`. No
`clean_build=true` declaration is needed. A recipe may set `clean_build=false`
to use the host build environment when necessary. In the chroot, the client
runs the normal build and packaging phases once, without starting another
nested clean build. On amd64, `debstall -IB <recipe>` offers i386 for clean
builds even when i386 is absent from the host's APT configuration. Enter `0`
to build only amd64 or `1` to build both amd64 and i386. For installations,
i386 must be enabled on the host. `-P` builds only the native architecture.

Published recipes with sidecar files must list them in `.debstall-files`.
A missing manifest (HTTP 404) is accepted for recipes without sidecar files;
other download failures stop the build. Explicit `--clean-build` always uses
a chroot, including for recipes with `clean_build=false`.

A recipe can set `multiarch=false` when its outputs cannot be installed for
multiple architectures together (for example a native compiler toolchain).
This suppresses the optional foreign-architecture menu; explicit
`--clean-build --arch i386` is still available. Exact dependencies between
siblings in a clean split recipe are validated against the completed `.deb`
group rather than requiring those versions to be present in APT beforehand.


For a recipe that delegates packaging to Debian, set
`debian_source="package_version.dsc"`. Keep the trusted `.dsc` next to the recipe.
Debstall selects the clean build automatically for these recipes with
`debstall -I <recipe>`. Published recipes list their sidecar paths in
`.debstall-files`, one per line.
The native architecture is always built. On an amd64 host with i386 enabled,
Debstall offers i386 through the same selection menu as optional dependencies
(`0` for none, `1` or `Y` to include it). With `-P` (for example,
`debstall -IP mesa`), only the native architecture is built, without prompting
for additional architectures.
Debstall checks its source archives against the SHA256 checksums in the descriptor.
It uses matching local files first, then the Debian main pool, then Debian
Snapshot if a file has left the pool.

Use `compatible=("debian:trixie")` to constrain the target release and
`debian_backports=true` to use that release's backports for binary dependencies.
Optional `debian_source_patches=("fix.patch")` entries are relative to the
recipe directory. Debstall applies them before APT reads `debian/control`.
Add `--check` to fetch and verify the source, apply patches and simulate build
dependency installation without compiling.

Use `--with-debs DIRECTORY` to install trusted local `.deb` prerequisites in
the clean chroot before resolving the patched source's dependencies. Pass
packages built for the target architecture. This also applies during
`--check`, so APT can check the source against those packages.

Use `pacbuilddeps=("path/to/recipe.pacscript")` in a local Debian source recipe
to build its prerequisites in the same chroot, including during `--check`.
Paths are relative to the declaring recipe and must stay within the copied
recipe tree. Debstall installs the prerequisite outputs in the chroot and
exports only the requested recipe's binaries. After compilation, Debstall
simulates the full runtime package group inside the chroot using its base
repositories and the package state from before build-only prerequisites
were installed. If that fails and backports were enabled for the build,
Debstall retries with backports in the chroot and reports when they are
required. This result describes the Debian chroot's repositories.
In a Debian source recipe, `pacdeps` lists local recipe paths for runtime
prerequisites. Their selected runtime packages join the requested recipe in
one APT install. Use `debian_runtime` to select the binary package names from
each Debian source build. Other recipes use `pacdeps` as repository package names.

The upstream Pacstall project and community links are included below.

---

<p align="center">
<a href="https://github.com/pacstall/pacstall/releases/latest"><img src="https://img.shields.io/github/v/release/pacstall/pacstall?color=red&style=flat-square"></a>
<a href="https://www.gnu.org/software/bash/"><img src="https://img.shields.io/badge/bash-v5-brightgreen?style=flat-square&logo" alt="Bash v5"></a>
  <a href="https://github.com/pacstall/pacstall/issues"><img src="https://img.shields.io/github/issues/pacstall/pacstall?style=flat-square"></a>
<a href="https://github.com/pacstall/pacstall/actions?query=workflow%3A%22test+install+script%22"><img src="https://img.shields.io/github/actions/workflow/status/pacstall/pacstall/test-pr.yml?branch=develop&style=flat-square"></a>
<a href="https://www.codefactor.io/repository/github/pacstall/pacstall"><img src="https://img.shields.io/codefactor/grade/github/pacstall/pacstall/develop?style=flat-square"></a>
<a href="https://github.com/pacstall/pacstall-programs"><img src="https://img.shields.io/github/commit-activity/m/pacstall/pacstall-programs?style=flat-square&label=user%20repo%20activity"></a><br>
<a href="https://github.com/pacstall/pacstall-programs"><img alt="pkg_count" src="https://img.shields.io/endpoint?url=https://ghloc.dev/api/pacstall/pacstall-programs/badge?filter=packagelist&style=flat-square&label=packages&color=%209b15"></a>
<a href="https://discord.gg/yzrjXJV6K8"><img src="https://img.shields.io/discord/839818021207801878?color=5865F2&label=Discord&logo=discord&logoColor=FFFFFF&style=flat-square"></a>
<a href="https://lemmy.ml/c/pacstall/"><img src="https://img.shields.io/badge/Lemmy-red?logo=lemmy&logoColor=white&style=flat-square"></a>

</p>

<p align="center"><b>PACSTALL</b></p>
<p align="center">
<a href="https://github.com/pacstall/pacstall"><img align="center" src="https://raw.githubusercontent.com/pacstall/website/master/client/public/pacstall.svg" width="200" height="200" alt="Pacstall Logo"></a>
</p>
<p align="center"><b>The AUR Ubuntu never had</b></p>

<p align="center">Pacstall is the AUR Ubuntu wishes it had. It takes the concept of the AUR and puts a spin on it, making it easier to install programs without scouring github repos and the likes.</p>
<p align="center">The list of available packages can be found <a href="https://pacstall.dev/packages">here</a>.</p>
</p>

---

### Features

* Supports creating native packages from binaries, git repositories, appimages,
release artifacts, and `.deb` packages.
* Create high quality prebuilt `.deb` packages for distribution to users.
* During upgrades, you always get the latest build off of the latest commit
from the developer for `-git` packages. No need to wait for the pacscript
maintainer to update the script!
* Ability to install programs from multiple repositories instead of a sole
centralized repository.
* Powerful and expressive package recipe format.

---

### Updating and uninstalling

Run `debstall -U` to update from the configured Debstall branch. Run
`debstall -U .` from a local Debstall checkout to install that revision.
When the installer recognizes an older Xdavius release, it copies the recipe
sources and metadata into Debstall's own directories. It also renames that
release's legacy `pacstall` command to `debstall`.

To uninstall a script installation, download and run the Debstall uninstaller:

```sh
curl -fL https://raw.githubusercontent.com/Xdavius/debstall/main/uninstall.sh -o uninstall-debstall.sh
bash uninstall-debstall.sh
```

### Basic Commands
Install `foo` (Equivalent of `apt install`):
```bash
debstall -I foo
```

Remove `foo` (Equivalent of `apt remove`):
```bash
debstall -R foo
```

Search for `foo` (Equivalent of `apt search`):
```bash
debstall -S foo
```

Adding a Repository:
```bash
debstall -A REPOSITORY_NAME
```

Update Debstall:
```bash
debstall -U
```

Update Packages (Equivalent of `apt upgrade`):
```bash
debstall -Up
```

These are the basic commands, for more info, run `debstall -h`

---
### Auto completions
Pacstall has fully supported auto completions for the `bash`, and `fish` shells. For the `ZSH` shell you can emulate the completions using the following commands.
#### Zsh auto completion
Zsh can emulate bash completion scripts by default so all you have to do is add these to your `.zshrc` or wherever you source things:
```bash
autoload bashcompinit
bashcompinit
source /usr/share/bash-completion/completions/debstall
```

---
### Translations

#### How you can help
* Work on translations into languages not finished yet by either editing the `misc/po/<language_code>.po` file, making a new one by running `cp misc/po/pacstall.pot misc/po/<language_code>.po`, or using Weblate (https://hosted.weblate.org/projects/pacstall/pacstall/). Once you have completed or partially completed a po file, make a PR and we will merge it! Our goal is to have as many languages translated as possible due to the amount of people who may not be fluent in English.

#### Supported languages

<a href="https://hosted.weblate.org/engage/pacstall/">
<img src="https://hosted.weblate.org/widgets/pacstall/-/pacstall/multi-blue.svg" alt="Translation status" />
</a>

### License
---
![GPLv3](https://www.gnu.org/graphics/gplv3-with-text-136x68.png)
```monospace
Pacstall is free software: you can redistribute it and/or modify
it under the terms of the GNU General Public License as published by
the Free Software Foundation, version 3 of the License

Pacstall is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with Pacstall. If not, see <https://www.gnu.org/licenses/>.
```

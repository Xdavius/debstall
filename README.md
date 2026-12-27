# Debstall

Debstall is Xdavius’s Debian-oriented fork of [Pacstall](https://github.com/pacstall/pacstall).
It uses the Pacstall recipe format and keeps its own configuration and package
metadata. It can be installed alongside upstream Pacstall.

See the [Debstall documentation](docs/README.md) for user and recipe guides.
For development, see the [Rust client plan](apps/debstall-rs/plan-lite.md)
and the [makedebpkg plan](apps/makedebpkg/plan-lite.md).

## Install on Debian 13

Run these commands in a **Debian** terminal. If you use an Arch Linux Distrobox
on a Debian host, open a terminal on the Debian host for the installation.
Use the `main` branch for both Debstall and its recipe repository.

```sh
sudo apt-get update
sudo apt-get install -y curl ca-certificates
curl -fL https://raw.githubusercontent.com/Xdavius/debstall/main/install.sh -o install-debstall.sh
sudo bash install-debstall.sh
debstall-sh -V
debstall-sh -S mesa
```

A fresh installation adds [Debstall Recipes](https://github.com/Xdavius/debstall-recipes).
If you already had a recipe list, the installer preserves it. To add Debstall
Recipes to that list, run:

```sh
debstall-sh -A https://raw.githubusercontent.com/Xdavius/debstall-recipes/main
```

To install the code from a checkout you are developing, run `sudo bash ./install.sh`
from its root. The standalone script downloaded above fetches the published client
from GitHub. From an installed client, `debstall-sh -U .` applies your local checkout,
and `debstall-sh -U` follows the configured update channel (`main` by default).

From the client checkout, you can test the normal installation path with the
small `zlib-probe` recipe checked into this repository:

```sh
debstall-sh -IP ./tests/fixtures/zlib-probe/zlib-probe.pacscript
debstall-sh -L
debstall-sh -R zlib-probe
```

## Installed recipes and distribution versions

In a terminal, `debstall-sh -L` groups installed binaries by recipe. Use
`debstall-sh -L --groups` to get that view when redirecting output. Plain `-L`
prints a flat list of installed names when piped. Debstall reads the package
state and its own control fields from dpkg.

```sh
debstall-sh -R mesa --dry-run            # Preview removing the recipe's binaries
debstall-sh -R mesa --restore --dry-run  # Preview switching them back to Debian
debstall-sh -R mesa --restore            # Apply the switch after reviewing APT's plan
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

## Search and select packages

```bash
debstall-sh mesa
debstall-sh -I mesa-vulkan-drivers
debstall-sh -I package1 package2
```

A search term can match a binary, a Debian source or a recipe. Results are
grouped by repository, suite and source version. Configured Backports
versions appear alongside the other available versions. Each APT result
shows the installed version, its priority and whether it is the default
candidate. Recipe results show the target suite and declared architectures.

Enter several result numbers or ranges, such as `1 3-5`, to choose the
packages to install. Debstall checks conflicting provider choices, downloads
the exact selected APT archives and verifies their SHA256 checksums. Recipes
with the same target suite and architecture share a build session. Selected
outputs and their dependencies are simulated and installed together by APT.
Repository recipes retain their existing repository setup menu.

```bash
debstall-sh mesa --dry-run --select '1 3-5'
debstall-sh -I package --select 2 --yes
debstall-sh -I ./mesa.debscript
```

`--dry-run` previews the selection. `--yes` requires explicit result numbers.
Result numbers refer to the displayed local indexes and configured catalogs.
`-S` displays search results and `--search-candidates` emits TSV rows.
Source failures are reported alongside accessible results. Search returns
`0` for matches, `1` for no matches and `2` for a source failure.

New catalogs publish `candidates.index` and `recipe-files.index`, generated
with `scripts/candidate-index.sh` in the recipes repository. Older catalogs
can provide `srclist` and `.debstall-files`. Discovery and selection use
Bash, AWK and Debian commands.

## APT repository recipes

A recipe ending in `-repo` can set up an APT source and offer packages from
it. Debstall reads the signed repository indexes in a temporary directory
and offers the compatible packages before installing the source. Press
Enter or choose `0` to install only the source.

```sh
debstall-sh -I nvidia-repo
debstall-sh --repo-packages nvidia-repo cuda-toolkit
debstall-sh -L --groups
```

Debstall installs the repository package and the selected packages in one
APT transaction. The repository package records the selection in
`X-Debstall-Selected-Packages`. dpkg provides the live installation status,
so a package removed with APT disappears from `-L`. Remove an individual
package with `debstall-sh -R PACKAGE` or preview removing the whole group with
`debstall-sh -R RECIPE --dry-run`.

Use `debstall-sh --repo-packages RECIPE` to add choices later. Explicit names
may include other packages from the same APT repository. With `-P`,
Debstall installs optional packages only when you name them explicitly.

### Upgrading APT repositories

`debstall-sh -Lu` checks the available versions of installed `-repo` recipes for
the current distribution and architecture. `debstall-sh -Up` installs those
updates first, refreshes the APT indexes and then proceeds with other recipe
updates. It keeps existing package selections for the updated repository.

When adapting a recipe to a new Debian release, update its APT source and
`compatible` values and increment `pkgver` or `pkgrel`. Publish the regenerated
`.SRCINFO` so clients can detect the newer compatible version after upgrading
Debian.

### Declaring package choices

Declare the source and the offered packages in the pacscript.

```bash
apt_repo_url='https://packages.example.org/debian/'
apt_repo_key='example-archive-keyring.gpg'
apt_repo_packages=(
    'example-driver: Hardware driver'
    'example-tools: Command-line tools'
)
```

Include the key file in `source` and give its checksum in `sha256sums`. A package
entry may be just a name or `name: description`. For an archive with a named
suite, set `apt_repo_suite='trixie'` and `apt_repo_components=('main')`.
The default suite is `/` for a flat archive.

The builder packages the APT source configuration, its signing key and the
list of offered packages. Debstall installs that package and handles the menu. The package name must end in `-repo`. The NVIDIA
recipe in Debstall Recipes is a complete example.

## Install from a checkout

Each application has its own Makefile. Use `make check` in its directory
to check the Bash sources. Use `DESTDIR` to stage one application for
packaging.

```sh
make -C apps/makedebpkg install DESTDIR="$PWD/stage-engine"
make -C apps/debstall-sh install DESTDIR="$PWD/stage-cli"
```

The Debstall Makefile uses `msgfmt` from gettext to compile the
translations. `install.sh` installs the runtime dependencies, calls both
Makefiles and preserves the existing recipe catalog and update channel.

## Building packages

`makedebpkg` is the standalone Bash builder in `apps/makedebpkg/`.
It reads a local pacscript and produces Debian packages. Debstall owns
catalog lookup, package selection, APT transactions and installed-package
tracking. Debstall calls the builder as a separate command and reads its
NUL-separated list of absolute package paths from `--print0`. The two
applications install their scripts into their own directories under
`/usr/share/`.

Debstall uses a fresh Debian chroot by default. A recipe that declares
`clean_build=false` uses the builder’s `--host` mode on the current system.
That mode runs with root privileges and may install build prerequisites
through APT. The generated packages still go through Debstall for the
installation transaction. The builder writes its diagnostics to stderr.

Clean builds use `/tmp` by default, which may be a tmpfs. For larger builds,
a recipe can set `clean_build_on_disk=true` to use `/var/tmp` for its chroot
and staging files. Users can choose another location with `DEBSTALL_TMPDIR`.
`makedebpkg` also accepts `TMPDIR` when `DEBSTALL_TMPDIR` is
unset. The chosen directory must be writable and accessible to mmdebstrap's
user namespace.

Build a local pacscript in a fresh Debian chroot from an x86-64 Linux system.
The installer adds the clean-build dependencies. If you are testing from a
checkout without installing the client, install them with
`sudo apt-get install mmdebstrap uidmap arch-test ca-certificates debian-archive-keyring`.
Build as a regular user with user namespaces and subordinate UID/GID ranges
enabled. From a Debstall checkout, try the included smoke recipe:

```sh
./makedebpkg --suite trixie --arch amd64 --output ./debs \
  ./tests/fixtures/zlib-probe/zlib-probe.pacscript
```

Use `--arch i386` to try the same recipe for 32-bit Debian. The recipe and
its sibling files are copied into the chroot, which uses Debian `main` for APT
and does not import the host's sources. The builder runs the build and
`check()` phases and simulates installing the results with APT. The output
must have the requested architecture (or `all`) and existing files are not
replaced. This is a build environment for **trusted local recipes**. If the
target suite lacks a build dependency for `i386`, the build fails in the chroot.

For scripts, `--print0` writes the absolute paths of the `.deb` files
produced by that run, separated by NUL bytes. Diagnostics go to stderr.
`--check` resolves build dependencies and exports no files.
`debstall-sh --clean-build` forwards its arguments to `makedebpkg`.

Recipes use a clean chroot by default with `debstall-sh -I <recipe>`. No
`clean_build=true` declaration is needed. A recipe may set `clean_build=false`
to use the host build environment when necessary. `makedebpkg` runs the
normal build and packaging phases once in the chroot. On amd64,
`debstall-sh -IB <recipe>` offers i386 for clean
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
`debstall-sh -I <recipe>`. Published recipes list their sidecar paths in
`.debstall-files`, one per line.
The native architecture is always built. On an amd64 host with i386 enabled,
Debstall offers i386 through the same selection menu as optional dependencies
(`0` for none, `1` or `Y` to include it). With `-P` (for example,
`debstall-sh -IP mesa`), only the native architecture is built, without prompting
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

Run `debstall-sh -U` to update from the configured Debstall branch. Run
`debstall-sh -U .` from a local Debstall checkout to install that revision. Both commands show the previous and
installed versions after a successful update.
When the installer recognizes an older Xdavius release, it copies the recipe
sources and metadata into Debstall's own directories. It also renames that
release's legacy `pacstall` command to `debstall-sh`.

To uninstall a script installation, download and run the Debstall uninstaller:

```sh
curl -fL https://raw.githubusercontent.com/Xdavius/debstall/main/uninstall.sh -o uninstall-debstall.sh
bash uninstall-debstall.sh
```

### Basic Commands
Install `foo` (Equivalent of `apt install`):
```bash
debstall-sh -I foo
```

Remove `foo` (Equivalent of `apt remove`):
```bash
debstall-sh -R foo
```

Search for `foo` (Equivalent of `apt search`):
```bash
debstall-sh -S foo
```

Adding a Repository:
```bash
debstall-sh -A REPOSITORY_NAME
```

Update Debstall:
```bash
debstall-sh -U
```

Update Packages (Equivalent of `apt upgrade`):
```bash
debstall-sh -Up
```

These are the basic commands, for more info, run `debstall-sh -h`

---
### Auto completions
Debstall provides completions for the `bash`, and `fish` shells. For the `ZSH` shell you can emulate the completions using the following commands.
#### Zsh auto completion
Zsh can emulate bash completion scripts by default so all you have to do is add these to your `.zshrc` or wherever you source things:
```bash
autoload bashcompinit
bashcompinit
source /usr/share/bash-completion/completions/debstall-sh
```

---
### Translations

Edit the relevant file in `apps/debstall-sh/po/`. To add a language, start from
`apps/debstall-sh/po/debstall-sh.pot` and add its code to `apps/debstall-sh/po/LINGUAS`.

### License
---
![GPLv3](https://www.gnu.org/graphics/gplv3-with-text-136x68.png)
```monospace
Debstall is free software: you can redistribute it and/or modify
it under the terms of the GNU General Public License as published by
the Free Software Foundation, version 3 of the License

Debstall is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with Debstall. If not, see <https://www.gnu.org/licenses/>.
```

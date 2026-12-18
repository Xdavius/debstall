# Debstall build options

## Clean build environment

By default, `debstall-sh -I` and `debstall-sh -IB` build ordinary recipes in a
fresh Debian chroot. The chroot uses Debian package sources for the target
suite. Use `makedebpkg` for an explicit local build with a
chosen suite, architecture and output directory. The explicit command
supports `amd64` and `i386` on x86-64.
[Prepare a build host](../README.md#building-packages)

| Setting                    | Effect                      |
| -------------------------- | --------------------------- |
| `clean_build=false`        | Use the host build path     |
| `clean_build_on_disk=true` | Build under /var/tmp        |
| `DEBSTALL_TMPDIR`          | Set the workspace directory |
| `--suite trixie`           | Set the target Debian suite |
| `--arch i386`              | Target 32-bit Debian        |
| `--output ./debs`          | Choose the export directory |

- `clean_build=false`
  Use the host build path for ordinary installation or build-only commands.
  Use the exact assignment shown for a recipe that needs it, such as a
  `-repo` bootstrap. An explicit `--clean-build` still uses a chroot.

- `clean_build_on_disk=true`
  Use `/var/tmp` as the default workspace for a large build. The usual
  default is `/tmp`.

- `DEBSTALL_TMPDIR`
  Override the temporary directory with a writable directory accessible to
  the build user namespace. Direct `--clean-build` also accepts `TMPDIR` as
  a fallback.

## System configuration

`makedebpkg` reads `/etc/makedebpkg.conf`, including builds started by
Debstall. Edit the file to set defaults for the build machine.

| Setting | Example | Effect |
| ------- | ------- | ------ |
| `BUILD_CORES` | `4` | Number of parallel build jobs |
| `TMPDIR` | `/var/tmp` | Absolute path to a writable build workspace |
| `SUITE` | `trixie` | Default Debian suite for chroot builds |

Use `NAME=value` with literal values and put comments on separate lines.
An empty value uses the built-in default. Use `--config FILE` to read
another file for a run. `--suite` takes precedence over `SUITE`.
`DEBSTALL_BUILD_CORES` takes precedence over `BUILD_CORES`.
For the workspace, the order is `DEBSTALL_TMPDIR`, the `TMPDIR`
environment variable, then the config value. When all are unset, the
builder uses the recipe’s default. A host build uses the installed
distribution.

## Declarative recipes

`makedebpkg` also accepts local `.debscript` files. The reader is written in
Bash and accepts quoted strings, booleans and arrays of quoted strings,
including multiline arrays, comments and trailing commas. String escapes
support quotes, backslashes and `b`, `t`, `n`, `f`, `r`. Unicode escapes,
multiline strings and TOML tables are unsupported.

```toml
pkgbase = "mesa"
pkgname = ["libegl-mesa0", "libgbm1", "libgl1-mesa-dri"]
source = "mesa"
from = "sid"
target = "trixie"
arch = ["amd64", "i386"]
debian_backports = true
patches = ["trixie-toolchain.patch"]
```

Names and shared fields follow pacscript conventions. `pkgname` is a string
for one binary package or an array for a split recipe. Split recipes declare
their shared root in `pkgbase`. For a single package, `pkgbase` defaults to
`pkgname`. Recipes omitting both use the filename for their root and export
the source package outputs. Metadata generation discovers these output names
from the Debian control file.

`pkgdesc`, `url`, `license`, `maintainer` and `repology` retain their pacscript
types. `pkgdesc` overrides binary descriptions, `url` supplies the homepage,
and the first `maintainer` entry supplies the source maintainer. Additional
maintainers become uploaders. License identifiers and Repology mappings are
included in `.SRCINFO`. Upstream license files supply the package copyright
file. Shared metadata applies to all binaries of a split recipe.

`source` accepts a Debian source package name with `from` set to its suite,
a local `.dsc`, or an HTTP(S) `.dsc` URL. Omit `from` for an explicit `.dsc`.
APT resolves named sources using signed Debian source indexes inside the
chroot. Remote descriptors fetch their source archives from the same URL
directory. Source archive SHA256 checksums are verified before extraction.

`target` defaults to `all`, which uses the command, configuration or host
suite. An explicit target must agree with `--suite`. `arch` restricts the
architectures accepted by `--arch`. Each invocation builds one architecture,
using the native architecture when `--arch` is omitted.

`debian_backports` and `clean_build_on_disk` default to false. The existing
workspace configuration takes precedence over `clean_build_on_disk`. `patches`, `pacbuilddeps`
and `pacdeps` default to empty arrays. Their paths and local descriptors
must stay inside the recipe directory. Prerequisites currently use Debian
source `.pacscript` recipes. `pkgname` selects exported binary packages.
Omitting it exports all produced packages, while an explicit empty selection
is rejected.

`makedepends` adds Debian build dependencies to the source control file.
`depends` adds runtime dependencies to each binary stanza, preserving existing
dependencies and substitution variables. Both default to empty arrays and
accept pacscript version constraints such as `libexample>=2.0`, architecture
qualifiers and alternatives using `|`. Debian relations such as
`libexample (>= 2.0)` are also accepted. The builder reuses the pacscript
formatter to produce Debian relationships. `provides`, `conflicts`, `breaks`,
`replaces`, `recommends`, `suggests` and `enhances` populate their corresponding
Debian fields and `.SRCINFO` metadata.

```toml
makedepends = ["pkg-config"]
depends = ["dkms"]
```

```sh
makedebpkg --validate ./mesa.debscript
makedebpkg --srcinfo ./mesa.debscript
makedebpkg --check --arch amd64 ./mesa.debscript
makedebpkg --arch amd64 --output ./packages ./mesa.debscript
```

Validation reads the recipe and checks its local files. The remaining
commands run through the Debian source backend. Existing `.pacscript`
recipes declaring `debian_source` use the same backend.

Git sources use `from = "git"` with `type = "dkms"` or
`buildsystem = "cargo"`. `branch` selects a branch and `tag` selects a fixed
tag. These fields are mutually exclusive. An omitted reference uses the
remote default branch. Numeric tags such as `0.9.2` or `v0.9.2` produce
`0.9.2-debstall1`. Other references use
`0~git<TIMESTAMP>.<COMMIT>`, using the commit timestamp in UTC and its first
12 hexadecimal digits.

The DKMS backend generates `debian/control`, `debian/rules`, the changelog
and the DKMS manifest from the recipe. It discards the upstream `debian/`
directory. It automatically adds `debhelper-compat` and `dh-sequence-dkms`
to the build dependencies. `makedepends` can add project-specific build
dependencies or specify constraints on these helpers. Declare `dkms` in
`depends`. The generated package contains
module sources and uses `dh_dkms` for its lifecycle scripts. DKMS compiles
the modules at installation for the installed kernels with headers.

For an unversioned `debhelper-compat` dependency, the DKMS backend reads
the debhelper candidate in the target chroot and selects the highest stable
compatibility level it provides. The generated control file records that
exact level. Target backports preferences apply to this lookup. An explicit
`debhelper-compat (= N)` dependency retains the requested level.

`dkms_name` specifies the module or module group name. It defaults to the
binary package name with a trailing `-dkms` removed. `dkms_config` selects
the configuration inside the Git tree, defaulting to `dkms.conf`. The
backend supplies `PACKAGE_NAME`, `PACKAGE_VERSION` and a `VERSION` file
from the recipe and selected commit. A DKMS recipe produces one binary
package with architecture `all`, named by `pkgname`. The generated source
control and changelog use `pkgbase`.

`dkms_sources` selects source files or directories to include under
`/usr/src/<module>-<version>`. It defaults to the source tree, excluding Git
and Debian packaging metadata. The generated `VERSION` and DKMS configuration
are always included. The it87 recipe selects its Makefile, compatibility
header and C source to exclude the upstream research documents.

`files` lists auxiliary files as `source:/absolute/package/destination`.
Sources are relative to the Git tree. These mappings accept letters,
digits, dots, underscores, plus signs, hyphens and slashes. Parent-directory
traversal is rejected. Executable files retain executable permissions.
For example, `install/modprobe.conf:/usr/lib/modprobe.d/xonedo.conf`
installs a module configuration alongside the DKMS sources.

`local_files` uses the same mapping syntax for files beside the `.debscript`.
Those files are checked before the build and copied into the package. The
xonedo recipe uses it to bundle the four dongle firmwares under
`/usr/lib/firmware/`. Their payloads are extracted from the CAB archives
referenced by upstream `install/firmware.sh` and checked against its SHA256
values. The recipe keeps these values in `firmware/SHA256SUMS`.

Catalogue discovery and installation read the generated recipe index.
`debstall-sh -I xboxctl` offers the available providers and architectures,
then builds the selected debscript through `makedebpkg`.

### Cargo automation

```toml
pkgname = "xboxctl"
source = "https://github.com/bb441db/xboxctl.git"
from = "git"
tag = "0.9.2"
buildsystem = "cargo"
target = "trixie"
arch = ["amd64"]
debian_backports = true
makedepends = ["rustc>=1.99", "cargo>=1.99"]
```

The Cargo backend generates the Debian control file, changelog and rules.
It automatically adds Cargo, Rust, pkgconf and a resolved debhelper
compatibility level. The target's Debian packages provide the toolchain.
`buildsystem = "auto"` also detects a Cargo manifest. `sourcedir` selects a
relative crate directory and defaults to `.`. A lockfile is required in
that directory or at the source root.

The preparation phase runs `cargo fetch --locked` as the build user. Build
and tests use `--frozen`, and installation uses `--locked --offline`.
The cache is shared by Cargo recipes in the same chroot session.
`DEBSTALL_BUILD_CORES` controls Cargo parallelism. Binary targets are
installed under `/usr/bin`, with runtime dependencies computed by
`dh_shlibdeps`. Each Cargo recipe produces one Debian binary package.
`files` and `local_files` support companion files, including xboxctl's
udev rules. Numeric tags supply `CI_VERSION` to upstream build scripts.


### Debstall split-package prototype

The recipe repository contains `packages/debstall/debstall.debscript`
beside its pacscript. This is a format prototype for the two packages
`makedebpkg` and `debstall-sh`. It introduces `pkgver`, `pkgrel`, a Git `tag`,
the debhelper `buildsystem`, and `[package.NAME]` tables with package-specific
metadata, dependencies, `sourcedir` and `backup` entries.

For this prototype, `buildsystem = "makefile"` selects the makefile helper.
Each package table identifies the source directory whose Makefile installs
into that binary package staging directory. `backup` identifies Debian
conffiles using package-relative paths. `tag` selects a fixed upstream tag
and is intended to be mutually exclusive with `branch`.

The reader supports Git tags and Cargo source directories. Makefile builds,
`pkgver`/`pkgrel` overrides and per-package tables in this prototype remain
to be implemented. The Git build path supports DKMS and Cargo recipes.
The prototype records the additional requirements for per-package installation. Its source selection matches the pacscript's
`v7.4.1` tag. The versioned dependency on `makedebpkg` also matches that
pacscript.

At that tag, the builder Makefile does not install `/etc/makedebpkg.conf`.
The pacscript's conditional conffile registration therefore has no effect
for this source revision. The prototype declares the configuration files
installed by the selected tag.

## Multiarch packages

| Declaration             | Effect                          |
| ----------------------- | ------------------------------- |
| `arch=('amd64' 'i386')` | Build for both architectures    |
| `multiarch=false`       | Skip the architecture prompt    |
| `coinstallable=true`    | Allow co-installation           |
| `autodepends=true`      | Detect ELF library dependencies |
| `private_libdirs`       | Extra library search paths      |

- `multiarch=false`
  Suppress the optional foreign-architecture prompt. An explicit clean build
  can still target a supported architecture.

- `coinstallable=true`
  Emit `Multi-Arch: same` for architecture-specific packages. Put native
  libraries under the architecture-specific `$libdir` and ensure any shared
  paths have identical content across architectures.

- `autodepends=true`
  Scan staged dynamically linked ELF files with `readelf` and
  `dpkg-shlibdeps`, then merge the results with runtime dependencies. Keep
  explicit entries in `depends` for requirements such as external tools or
  libraries loaded at runtime.

- `private_libdirs`
  Add a search directory relative to `$srcdir` when resolving private
  libraries for `autodepends`. Example value `('vendor/lib')`.

On amd64, an interactive clean export with `-IB` can offer an i386 build
even if the host APT configuration lacks i386. Installing the i386 package
on the host requires that architecture to be enabled in APT. `-P` selects
the native build through this route. MangoHud uses the same recipe for both
architectures and enables dependency detection and co-installation.
[mangohud.pacscript](https://github.com/Xdavius/debstall-recipes/blob/main/packages/mangohud/mangohud.pacscript)

## Rebuild a Debian source package

A recipe declaring `debian_source` delegates the compilation to Debian's
source package and its `debian/` instructions. Debstall reads SHA-256
checksums from the local `.dsc`, checks the source archives against them,
applies patches, and asks APT for dependencies from the patched
`debian/control`. Source archives can be supplied alongside the recipe or
fetched from the Debian pool and Debian Snapshot.

| Variable                | Effect                                   |
| ----------------------- | ---------------------------------------- |
| `debian_source`         | Scalar · Debian source descriptor        |
| `debian_source_patches` | Array · Patches applied before the build |
| `debian_backports`      | Boolean · Enable backports               |
| `pacbuilddeps`          | Array · Build-only prerequisite recipes  |
| `pacdeps`               | Array · Runtime prerequisite recipes     |
| `debian_runtime`        | Array · Select exported binaries         |

- `debian_source`
  Required `.dsc` filename beside the pacscript, such as
  `"libdrm_${pkgver}-${pkgrel}.dsc"`.

- Version of the generated packages
  Generate `.SRCINFO` with `makedebpkg --srcinfo RECIPE.pacscript`.
  The builder reads the source name and version from `debian/changelog`
  after applying the recipe patches. Debstall uses those generated values
  to plan upgrades. This runs as a regular user and stops before installing
  build dependencies or compiling binaries. In the recipe repository,
  `scripts/srcinfo.sh write RECIPE.pacscript` calls the builder
  automatically for a Debian source recipe.

- `debian_source_patches`
  Patch files relative to the recipe directory. They are applied in order
  before build dependency resolution, with strip level 1.

- `debian_backports`
  Set `true` to make the target release's backports available for dependency
  resolution. When installing the resulting packages, Debstall also checks
  whether the host enables its own release's backports. If missing, it asks
  to install `debian-backports-repo` before compilation. Declining stops the
  installation; with prompts disabled, install the repository recipe first.
  Export-only builds leave host sources unchanged. The final APT transaction
  tries the host's normal priorities first and uses `-t <release>-backports`
  only if that simulation fails and the recipe explicitly enables backports.

- `pacbuilddeps`
  Local prerequisite pacscripts built and installed in the same chroot for
  the build.

- `pacdeps`
  Local runtime prerequisite pacscripts whose selected binaries are exported
  and installed with the main package group.

- `debian_runtime`
  Select the binary package names to export and test as runtime outputs. An
  empty list uses the normal binary outputs.

Prerequisite recipe paths are relative to the declaring recipe and must stay
within the copied recipe tree. Publish the `.dsc`, patches, and prerequisite
recipe files through
[`.debstall-files`](maintaining-recipes.md#lay-out-the-recipe) for Pacscript
recipes. Mesa now uses a
[mesa.debscript](https://github.com/Xdavius/debstall-recipes/blob/feat/makedebpkg-rework/packages/mesa/mesa.debscript)
to rebuild the Debian Sid source for Debian 13 with a patched toolchain and
a selected set of runtime binaries. Its patches and prerequisite recipes
remain alongside the debscript.

This excerpt shows how the Mesa recipe distinguishes a build-only protocol
dependency from the runtime `libdrm` prerequisite.

```toml
pkgbase = "mesa"
source = "mesa"
from = "sid"
target = "trixie"
debian_backports = true
clean_build_on_disk = true
patches = ["trixie-toolchain.patch"]
pacbuilddeps = [
    "venus-protocol/venus-protocol-backport.pacscript",
    "wayland-protocols/wayland-protocols-backport.pacscript",
]
pacdeps = ["libdrm/libdrm-backport.pacscript"]
```

From the client checkout with the adjacent recipes repository, use `--check`
to fetch and verify the source, apply patches, and resolve build
dependencies without compiling Mesa itself. Prerequisite recipes declared by
Mesa may still be built in the chroot.

```sh
./makedebpkg --suite trixie --arch amd64 --check \
  ../recipes/packages/mesa/mesa.debscript
```

Add `--with-debs DIRECTORY` to install trusted local `.deb` prerequisites
for the target architecture before dependency resolution. Drop `--check` and
add `--output ./debs` for a full build. Debstall validates the selected
runtime group against the chroot package sources independently of build-only
prerequisites.

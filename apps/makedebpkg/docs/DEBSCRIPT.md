# Debscript maintainer guide

[sample.debscript](https://github.com/Xdavius/debstall-recipes/blob/feat/makedebpkg-rework/sample.debscript) lists the available fields
and possible values. It is a reference template, not an executable TOML recipe.
This guide explains required fields, defaults and current backend limits.
See [the samples](samples/README.md) for complete examples and source analysis cases.

## Required fields and source modes

Every recipe declares `pkgname`; recipes other than `meta` declare `source` or, for binary archives, `sources`. `pkgname` is the single name
of the recipe and the generated source package. `packages` lists the main
binary outputs when explicitly selected. `package.optional` lists additional
binary outputs that can be selected individually. For generated Git, DKMS
and the direct packaging types, omitting `packages` makes `pkgname` the main output.
For native Debian sources, including `.dsc` descriptors and named APT sources,
omitting `packages` selects every actual binary `.deb` output except those
listed in `package.optional`. The native source name comes from its packaging.

Optional binaries can also be organized into maintainer-defined groups using
`package.optional.GROUP`. Group names may contain ASCII letters, digits,
underscores and hyphens. A binary may belong to more than one group.
Choose the grouped syntax or the flat `package.optional` list for a recipe.
See [optional package group conventions](#optional-package-group-conventions)
for recommended names and Debian packaging practices.

```toml
pkgname = "libdrm"
source = "libdrm_2.4.134-3.dsc"
package.optional.dev = ["libdrm-dev"]
package.optional.tests = ["libdrm-tests"]
```

The engine still builds the native source with its upstream Debian rules, so
the optional development package is available to dependent builds. The actual
architecture-specific outputs are discovered after building. `[package.NAME]`
continues to provide per-binary metadata, including for optional binaries.
An optional native binary may be unavailable for a particular target
architecture. An explicit selection must match an actual built output.
Older declarations using `pkgbase` or an array-valued `pkgname` are accepted
for compatibility with existing catalogs.

For Git sources, use the HTTPS repository URL as `source` and select the
reference in `from`.

| Selector | Reference |
| --- | --- |
| `git` | Remote HEAD |
| `git:branch:<name>` | Named branch |
| `git:release` | Latest stable release published on GitHub |
| `git:tag` | First versioned tag in descending native Git version order, including prereleases |
| `git:tag:<name>` | Exact tag, including any prefix |
| `git:commit:<id>` | Full Git commit ID |

Declare `pkgver` explicitly. With a moving reference, use `pkgver = "latest"`
to derive the package version or supply a fixed version. For compiled sources,
a versioned tag supplies the version when available. HEAD and branches use a
generated version based on the commit timestamp and ID. A versioned tag must
be a valid Debian version after removing an optional `v` prefix.

A pinned tag or commit requires a fixed `pkgver` and a 64-digit `sha256` for the
committed source content before patches. Moving references can omit `sha256`
or declare `skip`. A provided digest is still verified. Calculate it with
`makedebpkg --git-sha256 LOCAL_REPOSITORY REFERENCE`.

Existing recipes with `from = "git"` and a separate `branch`, `tag` or `release`
field can still be read. Use one syntax per recipe.

For a named Debian source, `source` is its source-package name and `from` is the
source suite. The source suite can differ from the build target. Local `.dsc`
paths are relative to the recipe and do not require `from`. HTTPS `.dsc` URLs
require a descriptor checksum before acquisition. All component sizes and SHA256
values are checked before extraction.

A repository configuration recipe declares `source = "repository"`,
`type = "repository"`, `pkgver` and `[repository]`. Its name ends in `-repo` and
its package is architecture independent. See the [repository section](ENGINE.md#repository-recipes-and-metadata)
for keys, preferences, exact suites and variants.

## Recipe naming conventions

Use a recipe name that makes its acquisition method and update policy visible
in the catalogue. The following suffixes are recommended. A fixed source
version or a named Debian source can use the plain project name.

| Recipe suffix | Source and update policy |
| --- | --- |
| `-latest` | Compile the latest published stable Git release (`from = "git:release"`) or the latest versioned Git tag (`from = "git:tag"`). |
| `-git` | Follow Git HEAD or a named development branch. |
| `-bin` | Package a precompiled binary or archive at a fixed version. |
| `-deb` | Repackage an upstream Debian binary at a fixed version. |
| `-appimage` | Package an AppImage at a fixed version. |
| `-latest-bin` | Follow the latest published stable binary or archive release, or the release attached to the latest versioned tag. |
| `-latest-deb` | Follow the latest published `.deb` release, the release attached to the latest versioned tag, a matching candidate from an HTTPS APT index, or a moving HTTPS installer. |
| `-latest-appimage` | Follow a stable AppImage release, a versioned tag or a moving HTTPS URL. |
| `-dkms` | Package a DKMS module at a fixed source version. |
| `-dkms-git` | Follow Git HEAD or a named branch for a DKMS module. |
| `-repo` | Install an APT repository configuration. |

Use the recipe name for `pkgname`, the catalogue directory and the Debscript
filename. When a suffix is added to the recipe name, declare the actual Debian
binary package in `packages` to retain its established name for APT and package
dependencies.

```toml
pkgname = "mangohud-latest"
packages = ["mangohud"]
source = "https://github.com/flightlessmango/MangoHud.git"
from = "git:release"
pkgver = "latest"
buildsystem = "meson"
```

A recipe following a moving Git reference normally declares `pkgver = "latest"`
and omits `sha256`. The engine resolves the upstream version and records the
acquired commit and digest. For a floating release artifact, the engine verifies the published
SHA256 of the selected asset. These naming conventions describe the recipe;
source selection and packaging are controlled by the declared fields.

## Prebuilt artifacts and metapackages

The `binary`, `deb` and `appimage` types take an HTTPS URL or a file relative
to the recipe as `source`. Specify `pkgver` and the supported Debian
architectures. A direct artifact can use `pkgver = "latest"` with Repology. HTTPS
artifacts require a fixed or published remote SHA256 checksum, or an explicit
`sha256 = "skip"` for publishers that only offer an HTTPS download. With `skip`,
the engine computes and records the downloaded SHA256, verifies it before
reusing the cache, and refreshes the URL according to the metadata TTL and
`--refresh`. No independent publisher checksum is available in this mode.
Local files are snapshotted and any declared checksum is verified. For a
different artifact on another supported architecture, use `source.ARCH` with
Debian architecture names. `sha256.ARCH` and `sourcedir.ARCH` follow the same
format. A scalar value is shared by all architectures. Within a map, `.all`
provides a common fallback; otherwise declare a value for every supported
architecture. The previous `source_variants` tables remain readable.

```toml
pkgname = "example-tool"
type = "binary"
pkgver = "1.2"
arch = ["amd64", "arm64"]
source.amd64 = "https://example.org/tool-amd64.tar.gz"
source.arm64 = "https://example.org/tool-arm64.tar.gz"
sha256.amd64 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
sha256.arm64 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
files = ["tool:/usr/bin/example-tool"]
```

- `binary` extracts archives using libarchive or stages an individual file.
  Map archive contents with `files` and `folders`, including per-package
  mappings. An individual binary without mappings is installed in
  `/usr/bin/PKGNAME`. Archive mappings are relative to `sourcedir`, which
  defaults to the extraction root. Set `sourcedir = "auto"` to select the
  unique enclosing directory when the archive has exactly one top-level
  directory and no other entries. Otherwise the extraction root is used.
  For example, the mapping `files = ["bin/tool:/usr/bin/tool"]` works with
  an archive containing `tool-1.2/bin/tool`, even when the version changes.
- `appimage` extracts a type 2 AppImage inside the build environment and
  installs its contents in `/opt/PKGNAME`, a launcher in `/usr/bin/PKGNAME`,
  and available desktop entries, icons and AppStream metadata. The launcher
  is compiled from Rust within the target; `rustc` is added automatically as a
  build dependency. Declare the
  runtime dependencies of bundled applications explicitly. Additional file
  mappings can refer to the extracted AppImage tree.
- `deb` verifies the upstream binary name, full package version (`pkgver`,
  including any Debian revision and epoch), and architecture. The original
  payload, maintainer scripts and control metadata are retained, with a new
  package version and any extra declared relationships. `pkgdesc`, `maintainer`
  and `url` can override their matching metadata if supplied. This type
  produces one binary and does not apply payload or maintainer script mappings.
- `meta` builds a dependency-only package using normal Debian relationships.
  `source = "meta"` and `arch = ["all"]` are implicit if omitted.

```toml
pkgname = "desktop-tools"
type = "meta"
pkgver = "1"
depends = ["git", "curl", "vim | nano"]
```

Use `from = "url"` for a single moving HTTPS installer with `type = "deb"`
and `pkgver = "latest"`. The URL must not contain `${pkgver}` and needs no
`.deb` extension. The engine reads the version from the downloaded package
without querying Repology. Omit `sha256` or set it to `"skip"`. This trusts
the initial HTTPS download and verifies cached bytes against the computed
SHA256. The older form with `sha256 = "skip"` and no `from` remains valid.

```toml
pkgname = "discord-latest-deb"
packages = ["discord"]
pkgver = "latest"
type = "deb"
arch = ["amd64"]
source = "https://discord.com/api/downloads/distributions/app/installers/latest?channel=stable&platform=linux&arch=x64&format=deb"
from = "url"
```

For a type 2 AppImage, use the same URL mode with `type = "appimage"`.
The engine reads a single Debian-compatible `X-AppImage-Version` from the
`[Desktop Entry]` section of a top-level `.desktop` file. It ignores the
desktop specification's `Version` key. Missing, invalid or ambiguous versions
stop the build. Use a fixed version or Repology without `from` for such images.
The URL mode accepts one HTTPS source without a version template or Repology.

Binary artifacts still need an explicit version or Repology. For named HTTPS archives and architecture variants, `skip`
can be inherited just like a remote checksum.

Other direct artifact URLs and local files do not use `from` or `buildsystem`. Use the usual `depends`,
`recommends`, `suggests`, and local recipe dependencies as applicable.

For `binary`, `deb` and `appimage` release assets, set `source` to the GitHub
repository and use `from = "git:release"` or `from = "git:tag"`. Declare
`pkgver = "latest"` to derive the version. For a pinned artifact, use its
asset URL and a fixed `pkgver`.
The engine selects a matching release asset by type and target architecture.
A URL ending in `/releases/latest` is also accepted as a shorthand for this
selector. For projects such as FreeTube that publish their regular releases as
GitHub prereleases, use `from = "git:tag"` with the repository URL. The engine resolves the versioned Git tag and retrieves its published
GitHub release, including a prerelease if present. A tag without an associated
published release fails acquisition. An optional `filename` pattern containing `*` resolves ambiguity,
for example `filename = "tool-*-linux-*.tar.gz"`.

For a floating release, omit `sha256` or set it to `skip` to use the digest
published by GitHub. A declared SHA256 is checked and must match the published
digest when available. The downloaded files are always checked against a
SHA256 value. The version comes from the release tag for binary and AppImage
packages, or from the downloaded package's control metadata for `.deb` files.
A fixed `pkgver` takes precedence and is checked for an upstream `.deb`.
Use architecture-specific `source.ARCH` with fixed artifact URLs. Release metadata respects the
cache TTL and `--refresh`; all architectures in a single invocation use the
same release. The latest stable release and latest tag selectors have separate
cache entries. Validation and planning remain offline.

```toml
pkgname = "heroic-games-launcher"
packages = ["heroic"]
type = "deb"
arch = ["amd64", "arm64"]
source = "https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher.git"
from = "git:release"
pkgver = "latest"
```

## Debian binary artifacts from APT indexes

Use `type = "deb"`, `from = "apt"` and the HTTPS URL of an uncompressed
`Packages` index in `source`. The `packages` field identifies the upstream
binaries. `pkgver = "latest"` is optional: makedebpkg reads the matching records
for the requested architecture and selects the newest Debian version using
`dpkg --compare-versions`. A `${arch}` placeholder in the index URL expands to
the target architecture. The engine reads `Version`, `Filename` and `SHA256`,
resolves `Filename` relative to the repository root (the URL before `/dists/`,
or the index directory for a flat repository), and verifies the archive against
the published checksum before repackaging.

```toml
pkgname = "steam-latest-deb"
packages = ["steam-launcher"]
pkgver = "latest"
type = "deb"
arch = ["amd64"]
source = "https://repo.steampowered.com/steam/dists/stable/steam/binary-${arch}/Packages"
from = "apt"
```

This mode reads metadata via HTTPS using the same trust model as direct URLs
and remote checksums. The complete upstream Debian version includes the epoch.
An optional fixed `sha256` must match the published checksum. Each architecture
uses its corresponding index, and selected metadata respects the usual cache
TTL and `--refresh`. For an `arch = ["all"]` recipe, the index architecture is
the build target and the selected package must declare `Architecture: all`.
The ordinary `.deb` backend keeps the upstream payload and maintainer scripts,
including any repository configuration supplied by the upstream package itself.

Several independent upstream binaries can share a recipe. A single `source`
applies to all listed packages, or each `[package.NAME]` declares its own index
instead. Each binary becomes its own build job, keeping its own version and
checksum. Architecture-specific sources, `arch = ["all"]`, `pkgdesc`, `depends`
and an optional per-package fixed `sha256` are supported. Each output is repackaged separately.
The normal `--package NAME` selection controls which built outputs are published.

```toml
pkgname = "brave-latest-deb"
packages = ["brave-browser", "brave-browser-beta", "brave-browser-nightly", "brave-keyring"]
type = "deb"
from = "apt"
pkgver = "latest"
arch = ["amd64", "arm64"]

[package.brave-browser]
source = "https://brave-browser-apt-release.s3.brave.com/dists/stable/main/binary-${arch}/Packages"

[package.brave-browser-beta]
source = "https://brave-browser-apt-beta.s3.brave.com/dists/stable/main/binary-${arch}/Packages"

[package.brave-browser-nightly]
source = "https://brave-browser-apt-nightly.s3.brave.com/dists/stable/main/binary-${arch}/Packages"

[package.brave-keyring]
arch = ["all"]
source = "https://brave-browser-apt-release.s3.brave.com/dists/stable/main/binary-${arch}/Packages"
```

The `remote:` checksum selector also accepts an uncompressed HTTPS `Packages`
index as a checksum list. It finds the unique entry with the selected artifact's
filename and verifies its SHA256. This can be combined with Repology-based
version resolution for direct HTTPS artifact URLs.

## Multiple binary archives

For `type = "binary"`, use named `[sources.NAME]` tables to assemble multiple
fixed-version archives. Each archive is verified separately and extracted into
its own directory inside the build environment. The name prefixes `files` and
`folders` mappings so that identically named entries in different archives
remain independent. Local files are snapshotted and verified as usual; remote
archives require their own SHA256.

Each named source has its own `source`, `sha256` and optional `sourcedir`.
The default `sourcedir = "auto"` selects the unique enclosing directory. Use
`source.ARCH`, `sha256.ARCH` and `sourcedir.ARCH` inside `[sources.NAME]`
to select the archive for a target architecture. The recipe has one
version for all archives and output packages.

```toml
pkgname = "example-bin"
type = "binary"
pkgver = "1.2"
arch = ["amd64", "i386"]
packages = ["example", "example-data"]

[sources.tool]
source.amd64 = "https://example.org/tool-amd64.tar.xz"
source.i386 = "https://example.org/tool-i386.tar.xz"
sha256.amd64 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
sha256.i386 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
sourcedir.all = "auto"
sourcedir.i386 = "tool-1.2-i386/payload"

[sources.data]
source = "https://example.org/data.tar.xz"
sha256 = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"

[package.example]
files = ["tool/bin/example:/usr/bin/example"]

[package.example-data]
arch = ["all"]
folders = ["data/share:/usr/share/example"]
```

Named sources replace the single-source declaration, including the recipe-level
`source`, `sha256` and `sourcedir` fields. These archives use
explicit versions and checksums; floating GitHub assets retain the single-source
format.

## Sources grouped by binary package

For `type = "binary"`, an individual `[package.NAME]` may declare its own
`source`, `sha256` and `sourcedir`, each optionally keyed by architecture. The
archive belongs to that output, so its `files` and `folders` use paths relative
to the selected archive root. The root is automatically selected when the
archive has one enclosing directory. Use `@NAME/path` for an explicit mapping
from another package's archive or a named `[sources.NAME]` archive. Common
archives can still be declared in `[sources.NAME]`.

```toml
pkgname = "example-latest-bin"
type = "binary"
packages = ["example", "example-data"]
pkgver = "latest"
repology = ["project: example"]
arch = ["amd64", "i386"]
sha256 = "remote:${source}.sha256"

[package.example]
source.amd64 = "https://example.org/example-${pkgver}-amd64.tar.xz"
source.i386 = "https://example.org/example-${pkgver}-i386.tar.xz"
depends = ["example-data=${version}"]
folders = ["bin:/usr/bin"]

[package.example-data]
source = "https://example.org/example-data-${pkgver}.tar.xz"
arch = ["all"]
folders = ["share:/usr/share"]
```

A recipe-level `sha256 = "remote:..."` is the default for named sources and
package sources. A remote checksum declared on an individual source is also
inherited by its architecture variants when the variant has no explicit
checksum. Each variant may provide a fixed digest or a different remote URL.
A fixed digest is specific to its source.

## Remote checksums and Repology version resolution

For a direct HTTPS artifact, `sha256` can be a fixed digest or
`remote:<HTTPS URL>`. In remote references, `${source}` expands to the resolved
artifact URL and `${pkgver}` to the upstream version. A standalone `.sha256`
file or a checksum list in GNU `sha256sum` format can be used. The resolver
requires one matching entry for the artifact filename, or a single bare digest
when the file contains only that digest. The engine verifies the downloaded
artifact against the retrieved SHA256. A malformed response, missing or
ambiguous entry, or failed download aborts the build.

Direct `binary`, `deb` and `appimage` recipes may declare `pkgver = "latest"`
with one `repology = ["project: NAME"]` entry. The engine queries Repology for a
unique valid `newest` version and uses remote checksums or explicit `skip` for
HTTPS artifacts. A `.deb` from a mobile HTTPS URL with `sha256 = "skip"` derives
its version from the downloaded control metadata when no URL version template
is used.
`${pkgver}` can appear in artifact URLs and archive source directory paths.
Dependencies can use `${pkgver}` for the upstream version and `${version}`
for the generated Debian package version including the packaging revision.
For a followed `.deb`, Repology selects the release URL and the downloaded
package's control metadata provides its full Debian version.
Embedded versions are read after acquisition. Other metadata is resolved before acquisition;
validation and planning remain offline. The metadata respects the normal cache
TTL and `--refresh`, and is resolved consistently across the target groups in
one invocation. GitHub latest release recipes retain their existing resolution
mechanism.

## Versions, descriptions and defaults

`pkgrel` defaults to `1`. Git sources use the fixed `pkgver` if supplied. With `pkgver = "latest"`,
the source backend uses a resolved version tag or a generated Git version. Generated Git, repository, binary,
AppImage and metapackages use `UPSTREAM-makedebpkgREVISION`. Existing Debian
sources and repackaged Debian binaries retain their original version and append
`+makedebpkgREVISION`.

`epoch` is an optional non-negative TOML integer, for example `epoch = 2`.
It is a separate field from `pkgver`: `pkgver = "1.2"` with `epoch = 2`
produces `2:1.2-makedebpkg1`. Do not repeat an epoch inside `pkgver` when
declaring this field. Existing inline epochs remain accepted if the field
is absent. See [Debian's version format](https://www.debian.org/doc/debian-policy/ch-controlfields.html#version).

For Debian source rebuilds, omitting `epoch` preserves the source's epoch;
setting it explicitly replaces that epoch, including when set to zero.
Zero is normalized to an omitted prefix, as reported by Debian's package tools.
All binary outputs share the recipe's epoch. Cargo's upstream version and
DKMS module paths/versions exclude this Debian package comparison prefix.
Translated pacscripts use the same epoch field and the `makedebpkg` suffix.

`pkgdesc` supplies a short description, optionally followed by long paragraphs
separated by blank lines. `[package.NAME].pkgdesc` overrides it for one binary.
Provide meaningful long descriptions for packages checked with Lintian.
Repository packages have a generated long-description fallback when needed.

`sourcedir` defaults to `.`. Lists are empty unless declared. `backup` contains
configuration paths in generated Git packages, without an initial slash.
Package-specific backup entries supplement global entries; native Debian sources
retain their upstream conffile rules. Declared metadata includes `url`,
`license`, `maintainer` and the ordinary Debian package relationships.

`nproc_limit` optionally controls build parallelism for the whole recipe. Without
it, the engine uses the target's native `nproc` result. An integer `N` or string
`"N"` selects exactly N tasks; `"-N"` subtracts N from `nproc`; `":N"` divides
`nproc` by N, rounding down. N is a free numeric operand, not an enumerated choice.
Counts at or below zero become 1; division by zero also selects 1 task.
For example, with `nproc = 12`, `nproc_limit = "5"` selects 5 tasks, `"-5"`
selects 7 and `":5"` selects 2. Numeric `0` and negative numeric values select 1.
The engine passes the result to `dpkg-buildpackage`, `DEB_BUILD_OPTIONS` and
`CARGO_BUILD_JOBS`. Each recipe resolves its own limit even in a shared chroot.
This field does not run shell expressions. Pacscripts use `NCPU=$(nproc)` instead.

Choose a build suite using `target`, `--suite` or configuration. `target = "all"`
leaves that choice open; it does not mean an architecture-independent package.
`arch = ["all"]` does. Concrete architecture lists restrict allowed targets;
repeat `--arch` for an explicit multiarchitecture build. Conflicting choices fail.
Backports are enabled only when requested. Host APT sources are not imported.

## Build systems and native tools

When a Git recipe omits `buildsystem`, it installs its declared files and
folders directly, without running a configure, build, test or native install
phase. Set `buildsystem = "auto"` explicitly to detect a build system.

Git recipes may set `buildsystem` to:

- `makefile`: native Makefile phases with `/usr` prefixes and `DESTDIR`.
- `cmake`: native debhelper CMake phases with a separate build directory.
- `meson`: native debhelper Meson phases using Ninja and a separate build directory.
- `autoconf`: native Autoconf phases with a separate build directory.
  Configure inputs are regenerated with `dh_autoreconf`, including subdirectories.
  A supplied configure script without Autoconf inputs is used without regeneration.
- `cargo`: requires Cargo.toml and Cargo.lock, fetches locked dependencies and
  uses frozen build/test/install commands. Currently one output per recipe.
- `auto`: selects one supported system from its manifests. Conflicting systems
  require an explicit choice. Autoconf inputs and its generated Makefile form one
  system; independent CMake/Meson/Cargo/Makefile manifests remain potentially ambiguous.

`type = "dkms"` selects source packaging for DKMS, rather than a buildsystem.
It requires suitable module configuration and currently produces one `all`
package without compiling a kernel module during package creation.

The engine declares backend tools in `Build-Depends`: make and debhelper,
CMake for CMake, Meson/Ninja/pkgconf for Meson, Autoconf/Automake/libtool/dh-autoreconf for Autoconf, or the Cargo
and DKMS tools as applicable. Declare additional libraries and tools yourself
in `makedepends`; they do not automatically become runtime dependencies.

## Phase settings

```toml
[overrides]
prepare = ["./prepare-sources.sh"]
configure = ["-DENABLE_TOOLS=ON"]
build = []
test = []
install = []
```

This is a CMake-style configuration example. Configure options depend on the
selected backend. Autoconf might use `configure = ["--enable-tools"]` instead.

`prepare` contains shell commands, run in the recipe's global `sourcedir`
without privileges inside the chroot. For Autoconf it runs before autoreconf;
for the other backends it runs before configuration. It runs once per recipe,
not once per binary. No recipe command runs during host validation or packaging
generation.

`configure`, `build`, `test` and `install` contain additional literal arguments
to the standard phase commands. One array entry is one argument; spaces, quotes
and dollar signs remain literal. These fields do not replace whole functions.
An absent or empty array preserves the normal phase, including tests.
CMake passes test arguments to CTest and respects Debian's `nocheck` build option;
Makefile and Autoconf pass them to their native Make test target.

Makefile and Cargo have no standard configure command and reject nonempty
configure arguments. DKMS accepts prepare commands but rejects arguments for
compile/test/install phases. `clean` arguments and explicit test disabling are
not implemented. Debian source recipes retain upstream rules and reject these
Git phase arguments.

The native helpers follow [dh_auto_configure](https://manpages.debian.org/trixie/debhelper/dh_auto_configure.1.en.html)
and [dh_autoreconf](https://manpages.debian.org/trixie/dh-autoreconf/dh_autoreconf.1.en.html).

## Private shared libraries

`dh_libdir` is an optional setting for generated Git and binary artifact
recipes. Use it when the standard Debian `dh_shlibdeps` lookup needs additional
search directories, for example to locate libraries in private directories or
other binary package staging trees. Paths are literal and relative to the
root of the generated build directory. They are forwarded as individual `-l`
arguments to `dpkg-shlibdeps` through `dh_shlibdeps`, using absolute paths
inside the chroot at execution time.

```toml
dh_libdir = ["debian/example/usr/lib/private", "debian/example-data/usr/lib/example"]
```

The standard shared-library dependency calculation continues to run, including
its normal checks for dependency information. Native Debian source packages
retain their upstream rules. See [dh_shlibdeps](https://manpages.debian.org/trixie/debhelper/dh_shlibdeps.1.en.html).

## Architecture-independent binary outputs

In a generated Git or `type = "binary"` recipe, `[package.NAME]` may declare
`arch = ["all"]` for architecture-independent data. The recipe's global `arch`
still determines which target architectures can be built. Outputs without a
package-specific `arch` inherit the recipe's architecture policy. For example,
a recipe can produce a native executable and common data in the same build.

```toml
pkgname = "example"
packages = ["example", "example-data"]
arch = ["amd64", "i386"]

[package.example-data]
arch = ["all"]
```

This override is supported for generated Git packages except Cargo and for
binary artifacts. Native Debian sources and repackaged Debian binaries retain
the upstream architecture declarations. An independent binary output cannot be
coinstallable across architectures.

## Several binaries from one source directory

Makefile, CMake, Meson and Autoconf support several outputs from the same directory:

```toml
pkgname = "example"
packages = ["example", "example-data"]
source = "https://example.org/project.git"
from = "git"
pkgver = "latest"
sha256 = "skip"
buildsystem = "cmake"

[package.example]
install_files = ["usr/bin/example"]
depends = ["example-data"]

[package.example-data]
install_files = ["usr/share/example"]
```

The source is configured, built and tested once. Installation runs once into a
shared staging tree; `install_files` assigns installed files or directories to
each output while retaining their paths. Each output sharing that tree needs
an explicit nonempty assignment. Paths are literal, relative to the staged root,
without spaces, wildcards, substitutions or parent traversal. Overlapping
assignments are rejected, including a directory assigned to one output and its
child assigned to another.

Native `dh_install` performs the split. `dh_missing --fail-missing` checks the
staging trees so missing assignments fail instead of silently dropping files.
See [dh_install](https://manpages.debian.org/trixie/debhelper/dh_install.1.en.html).

Outputs with distinct `sourcedir` values continue to use separate native
installations. They may also use `install_files` when an explicit split is wanted.

## Optional package group conventions

Groups are maintainer-defined names for selecting binary outputs. Prefer short,
consistent lowercase names that describe what installing the group provides.
These suggested Debscript group names follow familiar Debian package names and
packaging practices.

| Group | Typical Debian binary names | Purpose |
| --- | --- | --- |
| `dev` | `libfoo-dev`, `libfoo-headers` | Headers, linker files, static libraries and build tools needed to develop against a library. Bare `extramakedepends` references automatically include the available members of this group. [Debian Policy §8.4](https://www.debian.org/doc/debian-policy/ch-sharedlibs.html#development-files) |
| `doc` | `foo-doc`, `foo-doc-fr` | Additional documentation and language-specific manuals. [Debian Policy §12.3](https://www.debian.org/doc/debian-policy/ch-docs.html#additional-documentation) |
| `tools` | `foo-tools`, `foo-utils` | Supplementary commands and runtime support tools. [Debian Policy §8.2](https://www.debian.org/doc/debian-policy/ch-sharedlibs.html#shared-library-support-files) |
| `tests` | `foo-tests`, `libdrm-tests` | Installed test programs and validation utilities. [Debian libdrm-tests](https://packages.debian.org/trixie/libdrm-tests) |
| `examples` | `foo-examples` | Separately packaged examples or demonstrations. |
| `data` or `common` | `foo-data`, `foo-common` | Additional datasets, artwork or shared resources that users can install separately. [Debian Developer's Reference](https://www.debian.org/doc/manuals/developers-reference/best-pkging-practices.en.html#architecture-independent-data) |
| Feature name | `mesa-opencl-icd`, `mesa-va-drivers` | Optional features, such as `opencl`, `video` or `plugins`. |

Keep the core executables and runtime libraries among the main outputs. Debian
packages containing shared runtime libraries normally include the library's
SONAME version in their names, such as `libdrm2`. Maintain these binary names
when declaring groups. [Debian Policy §8.1](https://www.debian.org/doc/debian-policy/ch-sharedlibs.html#run-time-shared-libraries)

Include shared resources required at runtime in the main outputs or declare the
appropriate `depends` relation. For example, `libdrm2` depends on `libdrm-common`,
so its common files belong to the runtime installation. For large architecture-independent
resources, Debian recommends considering a separate `Architecture: all` package.
[Debian libdrm2](https://packages.debian.org/trixie/libdrm2), [Debian Developer's Reference](https://www.debian.org/doc/manuals/developers-reference/best-pkging-practices.en.html#architecture-independent-data)

For example, a source that already produces these binary names might declare
the following outputs.

```toml
pkgname = "example"
packages = ["libexample1", "example-common"]

package.optional.dev = ["libexample-dev"]
package.optional.doc = ["libexample-doc"]
package.optional.tools = ["example-tools"]
package.optional.tests = ["example-tests"]
package.optional.plugins = ["example-plugin-extra"]
```

[Mesa](samples/13-mesa-local-dependencies/mesa.debscript) uses
`dev`, `video`, `opencl` and `tests`, while
[libdrm](samples/13-mesa-local-dependencies/libdrm/libdrm-backport.debscript)
uses `dev` and `tests`.

Use the ordinary `depends`, `recommends` and `suggests` relationships to express
actual package requirements. Debian Policy recommends at most `Recommends` for
separate documentation, or at most `Suggests` for the supplemental formats
described in the policy. [Debian Policy §12.3](https://www.debian.org/doc/debian-policy/ch-docs.html#additional-documentation)

Debhelper normally generates `-dbgsym` packages automatically. The engine
publishes the matching debug symbols with their selected parent binaries.
Explicitly packaged upstream debugging tools may use a custom `debug` group.
See [dh_strip](https://manpages.debian.org/trixie/debhelper/dh_strip.1.en.html)
and [Debian debug packages](https://wiki.debian.org/DebugPackage).

Groups can be selected in the CLI and used by local build or runtime dependencies.
See [dependencies and output selection](#dependencies-and-output-selection).

## Extra files and local inputs

`files` maps an existing file in the Git source tree or extracted prebuilt
artifact to a path inside the binary. `folders` recursively maps a source
directory and its contents, including subdirectories, hidden files and symbolic
links, preserving permissions. For binary archives, these mappings are relative
to the directory selected by `sourcedir`.
`local_files` maps a file beside the recipe. For a single-output recipe they can
be global. For split recipes put them in the appropriate package section:

```toml
[package.example-data]
install_files = ["usr/share/example"]
files = ["README:/usr/share/doc/example-data/README"]
folders = ["examples:/usr/share/example/examples"]
local_files = ["example.conf:/etc/example.conf"]
backup = ["etc/example.conf"]
```

All three mappings use `SOURCE:/DESTINATION`. For `folders`, the destination
names the directory containing the copied contents. Folder mappings run before
individual file mappings. Folder source paths are relative to the Git checkout
root and must name a subdirectory inside it.
They supplement the backend's staged installation. Local files are snapshotted
and verified before packaging, including the executable bit. Replacing the
original file after preparation does not change the snapshot. Native Debian source
packages retain their upstream file-installation rules.

## Dependencies and output selection

`makedepends` lists APT build packages; `depends` lists runtime relationships.
Package-specific `depends` supplements global relationships. Alternatives,
versions and architecture qualifiers are supported. Build profiles and explicit
architecture restriction lists in added relations remain unsupported.

`extramakedepends` and `extradepends` name local prerequisite recipes relative to
the current recipe. Extensions select the format. Debscript prerequisites build
first in the same compatible chroot. Pacscript prerequisites use the same Rust session when the Pacscript translator is installed. Repository recipes use these same lists;
no separate repository-dependency variables exist.

A bare recipe path in `extramakedepends` selects the main binaries and the
available members of its `dev` group. A bare `extradepends` reference selects
the main binaries. For example, Mesa requires libdrm's development files during
compilation and its main libraries at runtime.

```toml
extramakedepends = ["libdrm/libdrm-backport.debscript"]
extradepends = ["libdrm/libdrm-backport.debscript"]
```

The engine builds the prerequisite once even when both lists reference it.
Append `:GROUP` to explicitly select the group alongside its main binaries.
An explicit group selection controls which optional binaries are included,
including when the group is different from `dev`.
Repeat a reference with a different group to combine several groups. A grouped
prerequisite installs its main binaries, the selected group members and their
built dependencies inside the chroot. Flat optional lists retain their previous
availability to dependent builds. A build-only group is published only when
explicitly selected or required by runtime dependencies. Runtime references
add the selected group to generated Debian dependency metadata. Native Debian
sources keep their upstream runtime relations and include explicitly requested
optional group members.

A local reference can also select a single declared binary, such as
`"libdrm/libdrm-backport.debscript:libdrm-dev"`. This installs that binary and
its built runtime dependencies. Use `:package=NAME` to explicitly select a
binary when its name coincides with a group or when its name is only discovered
during a native Debian build. A bare recipe reference can be repeated alongside
an individual selector to include its default selection as well.

To publish a subset of declared binary outputs:

```sh
makedebpkg --suite trixie --arch amd64 \
  --package example --package another-tool recipe1.debscript recipe2.debscript
```

To include one or more named optional groups, repeat `--optional RECIPE:GROUP`:

```sh
makedebpkg --suite trixie --arch amd64 --optional mesa:dev --optional mesa:video mesa.debscript
```

Groups supplement the default publication or an explicit `--package` selection.
The recipe name is `pkgname`. The engine rejects unknown group names before
acquisition and includes the members available on the build targets.

The engine still builds and checks every selected recipe's outputs.
It publishes the requested names plus built packages required by their actual
`Depends`, `Pre-Depends` and repository metadata, transitively. When multiple
alternatives are built, they are conservatively retained. External APT packages
are not build outputs. Build-only prerequisites are not published unless selected
or required at runtime. Debug packages follow their associated selected binaries.

Unknown names fail before acquisition when the available binary names are known.
For implicit remote Debian sources, validation of a requested binary is deferred
until build outputs are available. `--plan --package NAME` displays the selection
without running APT. Final runtime closure is determined after building.
Without `--package`, publication keeps the main outputs and their built runtime
dependencies, including any optional package required transitively. Optional
packages remain available during the shared build session. A binary omitted
from both explicit `packages` and `package.optional` is excluded from selection.
Local descriptors provide potential candidate names offline. Architecture-specific
availability and any patched control changes are established during the build.
For an implicit remote source, the complete binary list becomes available only
after acquisition and build.

## Services and maintainer scripts

`[systemd]` has independent `enable` and `start` booleans, both false by default.
It applies to Git packages generated by Makefile, CMake, Meson, Autoconf, Cargo and DKMS.
Unit files must be installed by the build or declared file mappings. Native Debian
sources retain their upstream service policy; this section is rejected there.

`[scripts]` declares optional local paths for `preinst`, `postinst`, `prerm` and
`postrm`. `[package.NAME.scripts]` overrides individual global scripts. They are
included, never executed during host preparation, and are installed as mode 0755.
Use UTF-8 /bin/sh or /bin/bash scripts, optionally with `-e`, LF line endings and
exactly one standalone `#DEBHELPER#` line so automatic maintenance fragments remain.
Handle dpkg's arguments and error recovery and keep scripts idempotent.

Pacscript translation is supplied by the separately installed `makedebpkg-pacscript` plugin.
The translator maps Pacscript `pkgbase` (or its first original `pkgname`) to
the recipe name, and the binary names including `gives` to `packages`.
All translated binary outputs are main packages by default.
With the plugin installed, shell functions remain in the translator state and
execute in the common target chroot. Mixed formats and PAC prerequisites use
that same session. Without the plugin, PAC files and prerequisites are rejected before
downloads. Declarative phase arguments remain independent of this plugin.

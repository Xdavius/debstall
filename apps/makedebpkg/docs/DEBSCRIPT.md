# Debscript maintainer guide

[sample.debscript](https://github.com/Xdavius/debstall-recipes/blob/feat/makedebpkg-rework/sample.debscript) lists the available fields
and possible values. It is a reference template, not an executable TOML recipe.
This guide explains required fields, defaults and current backend limits.
See [the samples](samples/README.md) for complete examples and source analysis cases.

## Required fields and source modes

Every recipe declares `pkgname` and `source`. `pkgname` is either one binary
package name or an array of names. A split recipe may set `pkgbase` for the
source package; otherwise the first binary name supplies it.

For Git sources, set `from = "git"` and an HTTPS repository URL. Select at most
one of `branch`, `tag` and `release`. Without a selector, the engine uses HEAD.
`release` accepts a complete commit ID, a version tag or `latest`; the latter
currently queries GitHub's published latest stable release.

A tag or fixed release requires a 64-digit `sha256` value. For HEAD, a named
branch or `release = "latest"`, omitting the checksum has the same effect as
`skip`. A provided digest is still verified.
The Git digest covers committed source content before patches. Calculate it with
`makedebpkg --git-sha256 LOCAL_REPOSITORY REFERENCE`.

For a named Debian source, `source` is its source-package name and `from` is the
source suite. The source suite can differ from the build target. Local `.dsc`
paths are relative to the recipe and do not require `from`. HTTPS `.dsc` URLs
require a descriptor checksum before acquisition. All component sizes and SHA256
values are checked before extraction.

A repository configuration recipe declares `source = "repository"`,
`type = "repository"`, `pkgver` and `[repository]`. Its name ends in `-repo` and
its package is architecture independent. See the [repository section](ENGINE.md#repository-recipes-and-metadata)
for keys, preferences, exact suites and variants.

## Versions, descriptions and defaults

`pkgrel` defaults to `1`. Git `pkgver` uses an explicit value, then a resolved
version tag, or a generated Git version. Generated Git and repository packages
use `UPSTREAM-makedebpkgREVISION`. Existing Debian sources retain their original
version and append `+makedebpkgREVISION`.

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

## Several binaries from one source directory

Makefile, CMake, Meson and Autoconf support several outputs from the same directory:

```toml
pkgbase = "example"
pkgname = ["example", "example-data"]
source = "https://example.org/project.git"
from = "git"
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

## Extra files and local inputs

`files` maps an existing file in the Git source tree to a path inside the binary.
`folders` recursively maps a Git source directory and its contents, including
subdirectories, hidden files and symbolic links, preserving permissions.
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
first in the same compatible chroot. Pacscript prerequisites use the same Rust session when the optional Pacstall component is enabled. Repository recipes use these same lists;
no separate repository-dependency variables exist.

To publish a subset of declared binary outputs:

```sh
makedebpkg --suite trixie --arch amd64 \
  --package example --package another-tool recipe1.debscript recipe2.debscript
```

The engine still builds and checks every declared output in the invocation.
It publishes the requested names plus built packages required by their actual
`Depends`, `Pre-Depends` and repository metadata, transitively. When multiple
alternatives are built, they are conservatively retained. External APT packages
are not build outputs. Build-only prerequisites are not published unless selected
or required at runtime. Debug packages follow their associated selected binaries.

Unknown names fail before acquisition. `--plan --package NAME` displays the
selection without running APT; final runtime closure is determined after building.
Without `--package`, publication keeps all declared outputs and local prerequisites
as before. Selection does not override `pkgname`: a binary omitted from a Debian
source recipe's declaration cannot be selected through the CLI.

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

Pacscript translation belongs to the optional `pacstall` Cargo component.
With that feature enabled, shell functions remain in the internal model and
execute in the common target chroot. Mixed formats and PAC prerequisites use
that same session. Without it, PAC files and prerequisites are rejected before
downloads. Declarative phase arguments remain independent of this component.

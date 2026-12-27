# Build engine guide

## Build recipes

```sh
makedebpkg --suite trixie --arch amd64 --output-dir ./packages recipe1.debscript recipe2.debscript
makedebpkg --suite trixie --arch amd64 --print0 recipe1.debscript
```

Direct invocation supports Git Makefile, CMake, Meson, Autoconf and Cargo recipes,
Git DKMS source packages, native Debian source packages, repository packages,
prebuilt binaries, AppImages, repackaged `.deb` files and metapackages.
Omitting `buildsystem` on a Git recipe selects direct file installation.
An explicit `buildsystem = "auto"` selects one supported system only when unambiguous.
It requires native `git`, `curl` for downloads, `mmdebstrap`, `arch-test`, `unshare`, `chroot`, Debian archive
keys and working user namespaces with subordinate UID/GID mappings.
The control worker runs with the host filesystem root and invokes the
target's native tools through `chroot`, so it need not run against the
target's libc. Its executable snapshot and manifest are transferred through
mmdebstrap's copy hooks, without requiring access to private host paths.
Cross-architecture execution still requires the appropriate
native kernel or binfmt support.

Git sources, checksums, patches and generated packaging are prepared before
the bootstrap, without executing Makefiles. Debian source packages are acquired
and unpacked inside the session. Prebuilt artifacts are acquired and verified
in the session, then unpacked by the isolated build user. Repackaged `.deb`
files use the target's `dpkg-deb` with fakeroot to preserve upstream ownership
and maintainer scripts. Rust edits the control fields between extraction and
rebuilding; Rust also stages binary and AppImage payloads as the isolated
build user. AppImage launchers and the co-installability filter are compiled
from Rust within the target. GitHub `release = "latest"` selects a published stable
release for `binary`, `deb` and `appimage` recipes, using matching asset types,
architectures and optional filename patterns. The SHA256 is resolved before
download, and the actual Debian version is read in the target environment for
upstream `.deb` packages.
Each compatible group gets one
fresh chroot per invocation. APT installs build dependencies inside it;
`dpkg-buildpackage` runs as a separate unprivileged user in a separate PID
namespace for each recipe. Its remaining processes terminate with that namespace.
Builds run sequentially within each compatible group. Each recipe uses the target nproc result or its declared nproc_limit. Archives remain cached.
The current chroot does not provide complete isolation against hostile code;
network policy and stricter dependency declaration auditing remain open.

Local prerequisites use relative paths within the recipe's directory tree:

```toml
extramakedepends = ["tools/helper.debscript", "tools/helper.pacscript"]
extradepends = ["library.debscript", "library.pacscript"]
```

Both fields accept either format; the filename extension selects its reader.
The plan recursively resolves both formats, deduplicates prerequisites and
rejects cycles and incompatible target groups before starting a bootstrap.
Prerequisites build first; their declared binaries are installed through APT
before their consumer builds. Bare `extramakedepends` references select main
binaries and the available members of the `dev` group. `extramakedepends` adds binary names to
`Build-Depends`; for Git and translated PAC recipes, `extradepends` adds ordinary prerequisite names
to the consumer's `Depends`. Native Debian recipes retain upstream runtime
relations instead of automatically depending on every prerequisite output.
Version constraints can additionally be declared using the ordinary
`makedepends` and `depends` fields. Pacscript prerequisites use the same compatible build session.

All groups must succeed before publication. Files are copied into protected
storage, validated with the target's `dpkg-deb`, and checked again by SHA-256
after extraction. One rename without replacement publishes the invocation
under `packages/build-.../`; existing results are preserved. Filename
collisions with different contents fail, while identical files from multiple
groups are deduplicated. Debug packages and an integrity manifest are kept
in the published directory. Standard output contains only absolute paths of
declared binaries, including local prerequisites, with newline separators
or NUL separators under `--print0`. Debug package paths are excluded.
Diagnostics and native build output go to stderr.

Builds use the target's `nproc` result by default. A Debscript can set
`nproc_limit = "N"` (or integer N) for a fixed task count, `"-N"` to subtract N,
or `":N"` for integer division by N. Operands are arbitrary numbers. Counts
at or below zero, and division by zero, select one task. Limits apply per recipe
through `dpkg-buildpackage`, `DEB_BUILD_OPTIONS` and `CARGO_BUILD_JOBS`, without
splitting compatible recipes into different chroots. Pacscript `NCPU` is the
native `nproc` result, rather than a fixed value of one.

Repeat `--package NAME` to publish a subset of available binaries, including
optional outputs. Actual built runtime dependencies and required repository
packages are retained transitively. Matching debug packages remain in the
publication. Without this option, publication starts from the main outputs
of every recipe, excluding `package.optional` unless required at runtime.
Native Debian recipes without `packages` discover their binary outputs from
the actual build. The option also works with `--plan`, which validates names
when they are known before acquisition.

`package.optional.GROUP` defines a named subset of optional binaries. Repeat
`--optional RECIPE:GROUP` to add groups to the publication. Local prerequisite
references can append `:GROUP` to the recipe path. The worker installs the main
outputs, requested group outputs and built runtime dependency closure in the
shared chroot. Build-only groups do not become publication roots.
An individual binary selector (`:BINARY` or `:package=BINARY`) installs the
selected binary and its runtime dependency closure. An explicit group or
individual selector takes precedence over automatic inclusion of the `dev` group.

SIGINT and SIGTERM are forwarded to native process groups. The engine waits
for mmdebstrap cleanup and releases cache locks before returning an error.
Failure stops the invocation and discards unpublished outputs. Session logs
are retained privately under the environment cache's `logs/` directory.
Ordinary worker failures still export downloadable caches before the session
fails. No packages or extra repositories are installed on the host.

## Build systems and Debian sources

Git phase settings are grouped under `[overrides]`, after general metadata
in the sample. `prepare` lists preparation commands, run without privileges
in `sourcedir` before configuration. `configure`, `build`, `test` and `install` contain
additional arguments for the backend's standard commands, one argument per
array entry. These values do not replace the build process with recipe functions.
Arguments are quoted literally, and a backend without a requested phase reports
an error. Makefile and Cargo currently have no standard configure command.

`test` adds arguments to the Makefile/Autoconf test command, to CTest for CMake,
to the native Meson test command,
or to `cargo test --release --frozen`. CMake tests respect `nocheck`.
An omitted or empty list retains the standard
tests; it does not disable them. DKMS data packaging rejects nonempty test
arguments because it does not compile or test modules during package creation.

Git recipes may declare an independent service policy after `[overrides]`:

```toml
[systemd]
enable = false
start = false
```

Both values default to `false`, including when the section is absent.
`enable` permits enabling packaged system units at boot; `start` permits
starting them on installation and restarting them on upgrade. Generated
packaging uses `dh_installsystemd --no-enable` and/or `--no-start` for false
values. Unit files must still be installed by the build system or recipe file
mappings. No service is started on the build host. This policy applies to
Makefile, CMake, Meson, Autoconf, Cargo and DKMS recipes; it does not manage user services.
Native Debian sources retain their upstream service policy and reject an
explicit `[systemd]` section, as do repository configuration recipes.
See the [Debian helper documentation](https://manpages.debian.org/trixie/debhelper/dh_installsystemd.1.en.html).

Maintainer scripts belong to `[scripts]`, independently of build overrides:

```toml
[scripts]
preinst = "scripts/preinst"
postinst = "scripts/postinst"
prerm = "scripts/prerm"
postrm = "scripts/postrm"
```

Each field is optional and names a local file relative to the recipe. A global
script applies to every declared output; `[package.NAME.scripts]` overrides
individual scripts for that binary. Omitting a field keeps the global choice,
or the upstream Debian script when neither level declares it. An explicit
path replaces that binary's corresponding upstream script.

Scripts are UTF-8 `/bin/sh` or `/bin/bash` files (optionally with `-e`), with
LF line endings and exactly one standalone `#DEBHELPER#` line. For example:

```sh
#!/bin/sh
set -e

case "$1" in
    configure) : ;;
esac

#DEBHELPER#
exit 0
```

The marker preserves debhelper's generated maintenance actions, including
systemd handling. Write idempotent scripts that handle dpkg's arguments,
including upgrades and error recovery. Their contents are checked and
snapshotted, then copied with mode 0755 to `debian/PACKAGE.SCRIPT`; they are
never executed during recipe loading or preparation. This applies to Git,
repository and native Debian source recipes. No new runtime interpreter
dependency is added. See [Debian maintainer script policy](https://www.debian.org/doc/debian-policy/ch-maintainerscripts.html)
and [debhelper's script integration](https://manpages.debian.org/trixie/debhelper/debhelper.7.en.html).

`pkgdesc` supplies the short description and optional long paragraphs globally
or under `[package.NAME]`. Empty short descriptions and invalid control
characters are rejected.

Debian `source`/`from` names are resolved through signed source indexes of
the source suite. They do not change the build suite's binary repositories.
Local and HTTPS `.dsc` inputs are also supported; direct HTTPS descriptors
require `sha256`. Every listed component must have a valid SHA-256, size and
safe filename. Missing components can be fetched from the Debian pool or
the snapshot service, always verified by their SHA-256. Extraction and patches
run without privileges. The upstream packaging and binary architectures are
preserved. Requested binaries are published; other binaries needed by upstream
build rules can still be built. Native versions append `+makedebpkgREVISION`.

Cargo requires `Cargo.toml` and `Cargo.lock`. An unprivileged fetch precedes
`cargo build`, `test` and `install`, all using `--frozen`. Registry archives
are retained between jobs and invocations. Shared sparse indexes and Cargo
Git dependency caches remain future extensions.

DKMS adds `dh-sequence-dkms` to build dependencies and `dkms` to runtime
dependencies. It packages the declared source files and generates the module
configuration with the Debian package version. Building the package does not
compile a kernel module or install it on the host.

`--lintian` installs the native checker inside the session and rejects its
errors before publication. Warnings remain visible in the retained log.

Meson uses debhelper's native `meson` backend for configuration, build, tests,
installation and cleaning, with a separate build directory and Debian multiarch
library paths. The engine adds `meson`, `ninja-build` and `pkgconf` to build
dependencies. Configuration arguments extend the Debian defaults. Recipes that
need upstream subprojects can explicitly pass `--wrap-mode=default`.

## Coinstallable foreign payloads

Coinstallability is explicit: `coinstallable = true` in a debscript, or
`custom_fields=("Multi-Arch: same")` in a pacscript. Multiple declared architectures
never enable it automatically. For generated Git/PAC packaging, the orchestrator
detects the native Debian architecture before entering any target chroot.
Native outputs remain complete. Foreign coinstallable outputs retain only these
target-specific namespaces, including files and symbolic links below them:

```text
/usr/lib/<multiarch>/
/lib/<multiarch>/
/usr/include/<multiarch>/
/usr/include/finclude/<multiarch>/
/usr/lib/gcc/<gnu-target>/<version>/
/usr/lib/rustlib/<rust-target>/lib/
/usr/share/gdb/auto-load/usr/lib/<multiarch>/
```

The multiarch and GNU identifiers come from the target's `dpkg-architecture`;
the Rust target is mapped for supported Debian architectures. An unrecognized
Rust target never enables a wildcard directory. Shared directories such as
`/usr/bin`, `/usr/share`, `/etc`, `/usr/lib32` and `/usr/lib64` are not blanket
exceptions. No application-specific filename is built into the filter.

Only debscripts may add exact relative files with `coinstallable_files`, either
as a common array or an architecture-indexed table. For example:

```toml
coinstallable = true
coinstallable_files = { i386 = ["usr/share/vulkan/implicit_layer.d/MangoHud.x86.json"], amd64 = ["usr/share/vulkan/implicit_layer.d/MangoHud.x86_64.json"] }
```

A common declaration can instead use `coinstallable_files = ["usr/share/example/data"]`.
Declarations inside `[package."name"]` add files to the global declaration.
Each selected file must exist, even on a native build; missing files, directory
declarations, wildcard paths, parent traversal and symlink ancestors fail the build.
The maintainer is responsible for ensuring that declared files can coexist.
Pacscripts reject `coinstallable_files` and all its suffixed variants.

The generated hook uses native `sh` and `find`, without a new runtime dependency.
It runs before `dh_fixperms`, `dh_strip` and `dh_shlibdeps`, so removed executables
do not contribute debug files or inferred dependencies. Removed paths are logged;
generated conffiles entries are pruned accordingly. The engine does not compare
architectures, inspect installed packages or rewrite already-built archives.
Debian sources, including `.dsc` inputs, retain upstream packaging and never use
this filter. Repository packages and architecture-independent packages are excluded.

The namespaces follow the [Debian filesystem policy](https://www.debian.org/doc/debian-policy/ch-opersys.html#file-system-structure)
and the contents of Debian [libc6-dev](https://packages.debian.org/trixie/i386/libc6-dev/filelist),
[libstd-rust-dev](https://packages.debian.org/trixie/amd64/libstd-rust-dev/filelist),
and [libstdc++6](https://packages.debian.org/trixie/i386/libstdc%2B%2B6/filelist).

## Repository recipes and metadata

Use `source = "repository"`, `type = "repository"`, and `[repository]`.
The sample documents HTTPS URIs, suites, components, supported targets and
APT architectures, local keys with required SHA-256, pin priorities and package
suggestions. Variants select different URIs and keys for specific Debian suites.
Repository packages are `Architecture: all`; their APT architecture restrictions
are separate. Keys are scoped with `Signed-By`; configuration packages do not
run APT transactions. Fast Forward and Backports use priority 100.

A binary artifact may also use `from = "apt"`, `type = "deb"`, and an HTTPS
`Packages` index URL. The engine reads the package version, filename and SHA256
from the index, uses native Debian version comparison and publishes the selected
binary through the artifact backend. See the
[Debscript guide](DEBSCRIPT.md#debian-binary-artifacts-from-apt-indexes).

Repository recipes use the same `extramakedepends` and `extradepends` fields
as other recipe prerequisites. Their `type = "repository"` identifies them.
They participate in grouping and cache identities. The engine enables
their sources only inside the chroot. Runtime repository configuration packages
travel with the output, and binaries record their required repository names.
The future Debstall integration must preview the additional indexes, announce
required activation and include configuration packages in its reviewed transaction.
That client integration is separate from the current engine port.

The engine exposes `--shell-metadata`, `--metadata` and `--candidate-row` for
future data-only client integration. Shell metadata quotes all values and never
sources a debscript. Existing Bash clients and catalog scripts are unchanged.
Handling installed packages with legacy version suffixes remains client work.

## Pacscript translation

This section applies when the `makedebpkg-pacscript` translator is installed. See [the translator interface](TRANSLATORS.md).

The Rust reader follows [Pacscript 101](https://wiki.rhinolinux.org/dev/pacstall-101),
including its [variables](https://wiki.rhinolinux.org/dev/pacstall-101/Variables)
and [functions](https://wiki.rhinolinux.org/dev/pacstall-101/Functions).
It parses Bash with an embedded Tree-sitter grammar, evaluates only static
metadata, and translates it into the common recipe model. It never sources
recipes on the host and never invokes the old `makedebpkg` executable.
Compiling the grammar requires a C compiler, with no added Python dependency.

`prepare`, `build`, `check`, then `package` or `package_NAME` run as the target
build user. Each phase starts in `srcdir`. Shell state survives the first
three phases; each package function receives its own `pkgdir` and `pacname`
in a subshell. Helpers and heredocs are preserved verbatim. `configure` is
an ordinary helper, not an automatic PAC phase. Metadata overrides must be
literal assignments at the beginning of package functions. Global commands,
command substitutions in metadata and later metadata changes are rejected.
Static metadata accepts `+=`, earlier variable references, literal array indices,
array spreading (`"${items[@]}"`), defaults/alternates, lengths, substrings,
case conversion, prefix/suffix trimming and pattern replacement. These
expansions never consult host files. Unquoted pathname, brace and tilde expansion,
arithmetic, indirect expansion and executable metadata remain outside the contract.
Put executable logic in phase/helper functions; declare dependency metadata statically.
Quote interpolated array elements: expansions needing word splitting or pathname
expansion are rejected. Quoted/escaped glob patterns inside parameter operators
and Bash's special `&` replacement are outside this static subset.

The implementation supports simple/split names, `gives`, package descriptions,
ordinary relations, optional dependencies as `Suggests`, per-output `arch=all`,
`custom_fields=("Multi-Arch: same")`, `autodepends`, `private_libdirs`, backups,
and maintainer hooks. The translator maps `Multi-Arch: same` to the common
debscript `coinstallable = true` field, globally inherited or overridden per output.
`Multi-Arch: no` maps to false; absent declarations do not enable coinstallability.
The nonstandard PAC `coinstallable` variable is rejected, including target variants.
`Multi-Arch: foreign` and `allowed` are currently unsupported and rejected.
For native Debian sources, an omitted debscript field preserves upstream metadata.
`coinstallable = true` is incompatible with architecture-independent packages.
Versions use `UPSTREAM-makedebpkgREVISION`, optionally prefixed by `epoch`.
Version constraints between the recipe's own output packages use the common
`-makedebpkg` suffix, including translated legacy constraints. Maintainer functions are converted to
Debian install/upgrade/remove hooks; inspection never runs them on the host.

PAC architecture aliases `x86_64`, `aarch64`, `i686`, and `armv7h` map to
Debian `amd64`, `arm64`, `i386`, and `armhf`, including variant suffixes.

Sources support Git over HTTPS, HTTPS archives and local files with `sha256sums` or `sha512sums`,
including explicit `SKIP`, architecture/distribution source arrays, `noextract`,
and download/extraction renaming. Local inputs are snapshotted. Downloads are
verified before extraction by Debian libarchive inside the chroot. Pinned
sources are reverified on reuse; `SKIP` sources follow the configured TTL and
refresh policy. Rename destinations currently accept simple filenames only.
Internet remains available during builds and tests, including Cargo downloads.
`external_connection` is accepted for compatibility and has no engine effect.
Declared downloads and APT preparation happen before the build phases.

Git inputs accept `git+https://...` or an HTTPS URL ending in `.git`, with
optional `#branch=NAME`, `#tag=NAME` or `#commit=FULL_HASH`. Omitting the selector
tracks remote HEAD. Commits must use a full 40- or 64-digit hash. `name::`
selects the checkout directory; otherwise the repository basename is used.
PAC `@extraction` suffixes have no effect on Git directories.

Git acquisition uses the common native Git cache during host preparation,
with the configured TTL and `--refresh`. Objects are shared across recipes;
each build gets an independent, shallow detached checkout with its own `.git` directory
and `origin` remote. Source acquisition runs no recipe functions on the host.
The worker receives these prepared inputs in the common target chroot.

For Git, SHA256 checks the canonical committed paths, file modes and contents
before patches, using the same calculation as Debscript Git sources. Obtain it
with `makedebpkg --git-sha256 CHECKOUT COMMIT`. PAC `sha256sums` accepts that
64-digit checksum or explicit `SKIP`. `sha512sums` accepts the SHA512 hash of
the same canonical Git contents (`--git-sha512 CHECKOUT COMMIT`, 128 digits).
Both checksums are verified when declared for the same source. Other checksum
algorithms remain unsupported. The stricter Debscript rules for
`sha256 = "skip"` are unchanged. Git commits are recorded in the package
changelog. A `-git` recipe whose first source is Git receives `git_pkgver`
(the first eight commit digits) in its build phases; `pkgver` stays static.

Submodules are acquired recursively at their committed Git link, with the same
Git object cache and independent checkouts. HTTPS and relative submodule URLs
are supported; relative URLs resolve against the declared parent remote.
Cycles, invalid paths and missing module definitions are rejected; recursion is
bounded to 16 repositories along a path and 1000 modules per source.
Listing a checkout name in `nosubmodules` explicitly omits all its submodules.
Submodule commits also appear in the changelog.

Git LFS uses Debian's `git-lfs` as a build dependency for Git PAC sources.
Pointers remain untouched during host preparation and SHA256 verification.
The target build user hydrates them before recipe phases; the endpoint must use
HTTPS (`.lfsconfig` may supply `lfs.url`). Object sizes and SHA256 are verified,
including after checkout. Verified immutable objects share the persistent source
cache and survive the ordinary 24-hour metadata TTL. Corrupt cached objects are
downloaded again. No LFS executable or recipe filter runs on the host.

Debian is the only supported distribution. Ubuntu-specific metadata variants
and known Ubuntu release variants are ignored, including unsupported contents
inside those variants. Ubuntu entries in mixed compatibility lists are ignored;
a recipe declaring only Ubuntu compatibility remains outside the Debian target.
Debian constraints and variants still apply. `compatible` and `incompatible`
accept several distribution/release selectors and `*`, `?`, bracket patterns;
an exclusion wins. Debian numeric releases match their codenames. A single exact
Debian selector supplies the default suite; otherwise use `--suite` or the normal
configuration. Compatibility is checked for the actual planned target.

Supported arrays and scalars resolve variants in this order: base, `_ARCH`,
`_debian`, `_SUITE`, `_debian_ARCH`, `_SUITE_ARCH`. Arrays append; scalars such as
`gives` replace earlier values. For `-deb` recipes, source/checksum variants replace
earlier arrays. This includes dependencies, package relations, descriptions,
homepages, licenses, checks, conflicts and custom fields. Resolution happens
before grouping and applies to each package's static metadata. Identity fields
and local prerequisite paths cannot vary by target.

`makeconflicts` and `checkconflicts` become native `Build-Conflicts`; APT removes
conflicting packages before phases start in the shared chroot. `limit_kver`
checks the actual build kernel using Debian version comparisons.
`custom_fields=('Build-Note: value')` uses debhelper's `XB-` propagation into the
binary control file. Names must use capitalized hyphen-separated words without
digits; standard Debian fields and duplicates are rejected. Continuation lines
are formatted as control-field data.

Target-only helpers are `fancy_message`, `has_command`, `is_function`, `is_array`,
`array.contains`, `download`, `is_apt_package_installed`, `is_package_installed`,
plus `msg`, `msg2`, `warning`, `error`, `die`. Downloads use native curl over HTTPS.
APT queries inspect installed Debian packages and support version constraints;
`is_package_installed` recognizes the `-makedebpkg` and `+makedebpkg` version
markers as well as legacy `-pacscript` and `-pacstall` versions. There is no separate Pacstall database. Interactive prompts,
privilege elevation and installation-client helpers are not provided.

Both formats can share an invocation and local prerequisites, with the same
fresh chroot per compatible group, persistent caches, checks and atomic
publication. The supported contract is Debian recipes with static metadata,
HTTPS/local sources and isolated shell phases, rather than arbitrary host-side
Bash evaluation. Other source transports and client-side `mask` are outside
that contract. Unsupported metadata/source features produce explicit errors.
Detailed reader diagnostics, context and CLI help use the English/French catalogs.

`pacdeps` is deliberately rejected and outside the compatibility scope because
it does not distinguish build prerequisites from runtime dependencies. Use
explicit recipe paths in `extramakedepends` or `extradepends`; the engine never
guesses the dependency's role.

## Recipe validation

The engine reads debscripts and checks TOML syntax, field types, known
fields and initial semantic constraints. It accepts multiple files without
executing recipes.

```sh
makedebpkg --validate path/recipe1.debscript path/recipe2.debscript
```

Errors identify the file and relevant field. Validation continues with
other files when a recipe fails.

- Exit code 0 when all files pass the implemented checks.
- Exit code 1 for unreadable files or invalid recipes.
- Exit code 2 for incorrect command-line usage.

The recipes repository's `sample.debscript` lists fields and possible values.
Its placeholders do not form a buildable recipe for direct validation.

Validation checks dependency relation syntax and resolves local patches,
file mappings, legacy prerequisite paths and local `.dsc` files. Files must
exist, be regular files and resolve inside the recipe directory, including
when symlinks are involved. It does not resolve APT dependencies or verify
remote references. Local files must be checked again when copied to prevent
replacement between inspection and use. Local `.dsc` component files and
their checksums remain to be verified during source acquisition.
The two extra dependency fields are validated without executing recipes.
The four former format-specific fields are no longer accepted.
Explicit native chroot checks are described below.

## Build groups

```sh
makedebpkg --plan --suite trixie --arch amd64 \
  path/recipe1.debscript path/recipe2.debscript
```

`--plan` displays compatible groups by target suite, chroot architecture
and Backports configuration. Input order is preserved except when a local
prerequisite must precede its consumer.
The source suite, such as sid for Mesa, does not change the target suite.

Repeat `--arch` to prepare multiple architectures. Recipes restrict the
allowed targets. `arch = ["all"]` describes the output package while its
chroot still uses a concrete architecture. `--backports` enables Backports
for all groups in this request.

A conflict between `target` and `--suite` is an error. Repeated recipes and
binary package name collisions within one group are also errors.

Without an explicit architecture, the engine calls `dpkg --print-architecture`.
Without a concrete recipe target, it uses `--suite`, then the Debian suite
identified in `/etc/os-release`. Provide explicit targets on other host
distributions. Configuration files supply defaults as described below.

Planning creates no chroots and downloads nothing. It orders local recipes
of both formats; APT resolution happens only during builds. Declared repository
profiles participate in compatibility grouping.

## Language and translations

Write code, identifiers, comments and original messages in English.
User-facing messages use `rust-i18n` keys and embedded TOML catalogs under
`locales/`. Add each message to both `en.toml` and `fr.toml`, keeping its
interpolation parameters identical. Catalogs are compiled into the binary.
There is no gettext installation or runtime translation service.

The CLI selects French for French locales and English otherwise. It checks
the first nonempty value of `LC_ALL`, `LC_MESSAGES`, then `LANG`. `C` and
`POSIX` select English. Regional variants such as `fr_FR.UTF-8` and `fr_CA`
select French.

```sh
LC_ALL=C makedebpkg --help
LC_ALL=fr_FR.UTF-8 makedebpkg --help
```

Language selection is automatic. Translations are maintained in catalogs.
Diagnostics originating from TOML parsing, the operating system or external
tools may retain their original language. Human-readable messages are not
a stable machine interface.

## Development

```sh
make check
cargo clippy --locked --all-targets -- -D warnings
```

Direct dependencies are `serde` for typed deserialization, `toml` for parsing
and `rust-i18n` 3.1 for localization. `serde_json` reads release API responses. Source preparation uses `tempfile`
for staging directories, `sha2` for cache identities and `rustix` for
file locking and no-replace publication on Linux. The 3.1 line avoids a dependency in the
4.2 line requiring Rust newer than the declared minimum of 1.85.
Resolved versions are recorded in `Cargo.lock`.

Recipe tests use local copies of the five reference debscripts and an
additional output-collision fixture. Tests run without the recipes repository
or network access. Translation tests cover locale precedence, fallback,
interpolation and catalog consistency.

## Dependency relations

Each array entry declares one relation. Compact recipe syntax such as
`rustc>=1.99` and Debian syntax such as `rustc (>= 1.99)` produce the same
structured relation. The formatter emits Debian control syntax.
Alternatives use `|`. Multiarch qualifiers such as `:amd64`, `:any` and
`:native` are supported. Compact `<` and `>` normalize to `<<` and `>>`.

Alternatives are allowed in `depends`, `makedepends`, `recommends`, `suggests`
and package-level `depends`. Versioned `provides` only allows equality.
Version syntax checks include epochs and Debian revisions. APT and dpkg
will remain responsible for dependency resolution and version comparisons.

The current recipe grammar excludes comma-separated lists within an array
entry, architecture restriction lists and build profiles. These restrictions
apply to recipe fields. Existing Debian source packaging will continue to
use Debian tools for its own dependency expressions.

## Configuration and cache freshness

Planning reads `$XDG_CONFIG_HOME/makedebpkg-rs/config.toml` when available,
falling back to `$HOME/.config/makedebpkg-rs/config.toml` when the XDG base
is unset or relative. A missing default file is allowed. `--config FILE`
selects an explicit file, which must exist. `--validate` does not load
configuration and rejects planning-only options.

See [config.example.toml](samples/config.example.toml) for supported fields. Unknown
fields, invalid types, generic targets and overflowing lifetimes are errors.
A `cache_dir` in the configuration file must be absolute. No shell expansion
is performed on configuration values.

Explicit target options must be compatible with the recipe. A fixed recipe
suite takes precedence over a configuration-file default. Recipes without a
fixed suite use the configuration default before native host detection.
Architecture options override configuration defaults, subject to recipe
constraints. `backports = true` enables Backports globally, like `--backports`.

The persistent cache directory defaults to `$XDG_CACHE_HOME/makedebpkg-rs`,
then `$HOME/.cache/makedebpkg-rs`. `--cache-dir PATH` overrides it and accepts
relative paths from the current working directory. Planning only displays
this directory and never creates it.

```sh
makedebpkg --plan --config /usr/share/makedebpkg/docs/samples/config.example.toml --suite trixie --arch amd64 \
  --cache-ttl-hours 24 --refresh path/recipe.debscript
```

Metadata lifetime defaults to 24 hours, counted from the last successful
refresh. Reads do not renew it. `--cache-ttl-hours N` overrides the file value.
Zero always requires a refresh. `--refresh` bypasses freshness without deleting
cached archives. An expired, malformed or future timestamp cannot prove freshness.
Failed refreshes preserve the previous success timestamp. Successful timestamps
are published atomically.

The freshness API currently manages metadata timestamps. Native chroot checks
also reuse APT archives with environment-specific keys and session locks.
The Git source API also uses freshness metadata, as described below. Index
lists use the same freshness policy, and immutable Debian components are retained
with integrity verification. The plan does not run
refresh callbacks. Each build command creates fresh chroots while
reusing verified downloads according to the agreed policy.

## Native chroot checks

```sh
makedebpkg --check-chroots --suite trixie --arch amd64 \
  path/recipe1.debscript path/recipe2.debscript
```

This explicit mode downloads Debian packages and creates temporary environments.
It requires native `mmdebstrap`, `arch-test`, Debian archive keyrings and working
Linux namespace support. It uses `--mode=unshare`. Ordinary users also need
subordinate UID/GID mappings and their native mapping tools. The engine does
not invoke sudo or activate repositories on the host.

Each compatible group gets one minimal APT chroot. Checks for all recipes in
that group run before mmdebstrap removes the temporary root. A second command
creates new roots. This mode checks the environment and does not compile recipes,
install their build dependencies or prepare their sources.

APT archives are synchronized into and out of the temporary root and retained
under `CACHE/apt/debian-v1-SUITE-ARCH-POLICY[-REPOSITORY-HASH]/archives`.
A Rust-held native flock serializes
sessions writing the same cache. APT verifies downloaded archives against its
repository metadata. Successful bootstraps preserve their archives; archive
recovery after a failed bootstrap itself remains limited to mmdebstrap's hooks.

Fresh index lists are reused for 24 hours by default, verified before use.
Expired, modified or forced indexes are refreshed. Reads do not renew timestamps.
Backports and declared third-party repositories are scoped to their groups.

Builds and `--check-chroots` apply the same `--cache-ttl-hours` and `--refresh`
policy. Both install declared third-party repository configuration inside the
temporary environment and refresh its indexes when necessary. Failed repository
updates fail the check. Exported indexes replace the cache as a complete set,
so stale or injected list files cannot survive a successful refresh.

mmdebstrap owns normal cleanup and reports failures to the engine. SIGINT
and SIGTERM are forwarded to its process group. A Rust-held native flock covers
the bootstrap and cache publication, including cancellation while waiting.
The engine does not promise cleanup after SIGKILL or machine failure.

The native smoke test is opt-in because it requires network access and namespace
permissions. It creates minimal environments without building recipes.

```sh
cargo test --locked --test chroot native_sessions -- --ignored --nocapture
```

The extended native index test adds a signed Debian security repository and
checks fresh reuse, expiration, an unexpected cache file and forced refresh:

```sh
cargo test --locked --test chroot native_index_cache -- --ignored --nocapture
```

Run the native tests as an unprivileged user with subordinate UID/GID mappings.
`MAKEDEBPKG_TEST_CACHE` can provide a persistent archive cache between tests;
`MAKEDEBPKG_TEST_ENGINE` selects the engine executable when test binaries are
copied into a Debian environment. These are test harness settings.

The real repository package test requires `MAKEDEBPKG_RECIPES` to point to the
recipes checkout. It builds all five trixie repository configuration packages
through the engine with `--lintian` and inspects their keys and preference files.
It also builds and inspects NVIDIA's bookworm data-package variant with native
tools; this does not bootstrap or validate an entire bookworm environment.

Generated repository packages use a stable 2000-01-01 epoch instead of Unix
epoch zero, avoiding invalid ancient file dates while keeping their metadata
reproducible. A short-only description receives a repository-specific long
description. Their Lintian overrides cover only the exact `.sources` and, when
declared, `.pref` paths that these configuration packages intentionally install.
All other errors still fail publication. These exceptions address the general
[APT sources rule](https://lintian.debian.org/tags/package-installs-apt-sources.html)
and [APT preferences rule](https://lintian.debian.org/tags/package-installs-apt-preferences.html).
Custom binary headers are declared as `XB-X-Debstall-*` in source control so
dpkg propagates them as `X-Debstall-*` in the resulting `.deb`.

```sh
cargo test --locked --test backends native_real_repository -- --ignored --nocapture
```

Rust 1.85.1 validation uses a temporary Debian container and the locked dependency set.
`ignore` is locked to 0.4.23 because 0.4.30 uses syntax unavailable in Rust 1.85
while declaring a lower minimum. Keep the minimum-toolchain test when updating
transitive dependencies.

## Git source acquisition

The `sources::GitSource` API acquires Git sources with the native Git tool.
CLI builds invoke it before starting mmdebstrap, without executing recipe
build commands. The resulting private bundles are copied into the session.
Recipe Git sources use HTTPS. The explicit local-repository transport is
used for native offline tests and is not accepted by recipe loading.

The API supports a branch, a tag or remote HEAD and returns the exact commit,
resolved reference and prepared source directory. Annotated tags are preserved.
Tag signatures are not verified. Debscript builds do not yet acquire submodules
or LFS objects; the PAC adapter implements those extra steps as described above.

A SHA-256 identity separates repositories in the cache. Objects are shared
between references in a repository. Each requested reference has its own
freshness marker using the configured lifetime and forced-refresh policy.
A kernel file lock covers refresh and checkout. Failed fetches do not renew
freshness or publish a partial worktree. A missing cached repository cannot
be hidden by a fresh timestamp.

Each acquisition prepares an independent detached checkout with copied
objects. It does not depend on cached alternates or hardlinks. The existing
output destination is never overwritten, including during concurrent
publication. Newly created source cache directories and published worktrees
are private to their owner. Existing cache directory permissions are retained.

Git commands receive separate arguments. The runner clears inherited Git
configuration overrides, disables system/user configuration, hooks, external
helper transport and automatic submodule fetching. It preserves proxy settings
and configured certificate paths, and does not prompt for credentials.

After checkout, `PreparedGit::source_directory` verifies that the selected
subdirectory resolves inside the prepared source tree. Further file copying
and patch application must enforce their own containment checks.

## Prepared recipe bundles

`GitSource::prepare_recipe` prepares a private source bundle before any build.
The bundle is published only after all preparation steps succeed.

```text
prepared/
├── recipe.debscript
├── provenance.toml
├── inputs/
│   ├── 0000.input
│   └── ...
└── source/
```

The recipe text and local inputs are snapshotted before acquisition. Input
files are reopened through directory file descriptors without following
replacement symlinks. Each snapshot records its declared name, field and
SHA-256 digest. The versioned provenance file also records the recipe digest,
source reference and exact Git commit.

Patches are applied in recipe order using native `git apply --index`, with a
check before each application. Git's path checks stay enabled. The original
repository and persistent object cache remain unchanged by the patches.
A failure discards the entire staging bundle, including previously applied
patches. Existing destinations are never overwritten.

After patching, the global and per-package `sourcedir` directories and the
origins of `files` mappings must resolve inside the prepared source tree.
Local file snapshots remain available independently of the recipe directory.
They are not installed into the target filesystem during this preparation.
Legacy prerequisite files are copied without execution or recursive resolution.

This API is integrated with CLI builds and the generated Git packaging backends.
It does not prepare Debian `.dsc` sources.
The provenance format is internal and versioned for future evolution.

## Generated Git binary packaging

`packaging::generate` creates `debian/control`, `changelog`, `rules`,
source-format metadata and conffile declarations in prepared Git sources.
An existing `debian` path is preserved and reported as a conflict. The
packaging directory is published only after generation succeeds.

Generated Git packaging uses debhelper compatibility level 13. It adds `make`
and `debhelper-compat (= 13)` to `Build-Depends`, together with normalized
recipe `makedepends`. Other compatibility levels remain unsupported here.

Versions use `UPSTREAM-makedebpkgREVISION`, with revision 1 by default.
The optional integer `epoch` prefixes the Debian package version, for example
`epoch = 2` produces `2:UPSTREAM-makedebpkgREVISION`. Zero omits the prefix.
Keep `pkgver` separate from `epoch`; upstream Cargo and DKMS versions exclude
this prefix. Debian source rebuilds inherit the source epoch unless overridden.
The upstream value comes from `pkgver`, then a valid numeric tag with an
optional leading `v`. Branch builds otherwise use
`0~gitCOMMIT_TIMESTAMP.SHORT_COMMIT`. Equal upstream versions with older
`debstall` or `pacstall` revisions may sort higher under dpkg. Migration
must be handled explicitly before replacing installed packages.

Makefile phases use `dh_auto_build`, `dh_auto_test`, `dh_auto_clean` and
`dh_auto_install`, with `/usr` prefixes and per-package `DESTDIR` directories.
Make and shell metacharacters in source paths are escaped separately.
Split outputs may share one source directory using per-package `install_files`.
Their build and installation run once; native helpers split the staging tree
and reject unassigned files. Per-package `files`, `folders` and `local_files` add source files,
recursive source directories and local files to the chosen binary. Distinct source directories still use
separate installations. See [the maintainer guide](DEBSCRIPT.md).

Package descriptions and source directories override global values.
Package dependencies and backup lists extend global values. Debhelper marks
files under `/etc` as conffiles automatically. Explicit backup declarations
outside `/etc` are added without duplicating those automatic entries.

`dh_shlibdeps` computes ELF runtime dependencies. Non-ELF packages receive
an empty default substitution variable without artificial library dependencies.
Manual runtime dependencies are preserved. Added local files are checked
against their recorded SHA-256 digest and installed with executable or data
permissions according to their original mode. Source provenance format 3
records those modes and the source checksum while private input snapshots remain mode 0600.

The generator copies an upstream LICENSE or COPYING file when available.
Its fallback records the declared license identifiers and source URL.
Complete copyright and license metadata still need maintainer review.
Source archive generation remains unimplemented; Lintian validation is opt-in.

`build::debian::build` invokes native `dpkg-buildpackage` as an unprivileged
user in an already prepared target environment. It rejects root execution.
It checks output package names, source names, versions and architectures,
and returns declared packages separately from generated debug packages.
Build dependencies must already be installed in that environment.

The APIs are wired into the CLI and mmdebstrap control worker. Their native
smoke test builds a tiny C program and a data package, extracts both and
checks the executable, runtime library dependency and conffiles. It does
not install packages on the host.

```sh
cargo test --locked --test packaging native_makefile_build -- --ignored --nocapture
```

## Release selection and source checksums

`release`, `tag` and `branch` are mutually exclusive Git selectors.

```toml
source = "https://github.com/owner/project.git"
from = "git"
release = "latest"
sha256 = "skip"
```

A fixed `release` accepts a complete Git commit ID or a release version.
Versions resolve to the exact tag first, then to the same version prefixed
with `v` when appropriate. `latest` uses GitHub's published latest stable
release API. Other hosting providers
need their own release API integration and currently report an unsupported
provider error for `latest`. Fixed versions and commits use native Git.

The resolved tag and commit are recorded. The selected tag supplies the
package version when `pkgver` is absent. An explicit `pkgver` remains an
intentional version override. Latest release metadata follows the cache
lifetime, normally 24 hours, and the forced-refresh policy. Failed API requests
report an error without silently selecting an unrelated tag.

A Git `tag` or fixed `release` requires `sha256` with 64 hexadecimal digits.
For HEAD, a named `branch` or `release = "latest"`, the checksum is optional.
Omitting it has the same effect as `skip`; an explicitly provided digest is
still verified. Other sources reject the `skip` value.

For Git, the checksum describes the committed source snapshot before patches.
Use the maintenance command to calculate it from a local repository.

```sh
makedebpkg --git-sha256 /path/to/repository v1.2.3
```

It prints only the digest. The versioned digest covers every tracked path,
file mode and blob byte, including symlink targets and export-ignored files.
Working-tree changes and commit dates do not affect it. Gitlink entries
contribute their referenced commit IDs. Recursive submodule contents remain
unsupported. The digest works with Git SHA-1 and SHA-256 object formats.
A reference vector protects this encoding from accidental changes.

Preparation computes and compares the digest before applying patches. A
mismatch reports expected and actual values and publishes no recipe bundle.
Provenance format 3 records the actual source digest even when `skip` is used.
For a local `.dsc`, an explicitly supplied checksum is the ordinary SHA-256
of its raw file bytes and is verified during recipe loading. Downloading
remote descriptors follows the acquisition and component checks described above.

Pinned Git recipes contain expected checksums. Existing pacscripts remain
available for older clients during migration. Static metadata fixtures use placeholder hashes only for
schema and planning tests. Acquisition tests generate real expected digests
from their small local repositories.

The GitHub behavior follows the [latest release endpoint](https://docs.github.com/en/rest/releases/releases#get-the-latest-release).

## Moving AppImage URLs

For `type = "appimage"`, `from = "url"` and `pkgver = "latest"`, the target
installs `squashfs-tools` alongside the usual build tools. Before generating
Debian packaging, the unprivileged build user reads the root desktop metadata
with `unsquashfs -cat` (1 MiB limit). The SquashFS payload must immediately
follow the ELF section header table. Version detection does not execute the
AppImage. The usual extraction stage reuses the same downloaded file.

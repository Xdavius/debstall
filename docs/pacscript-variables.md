# Pacscript variables

Scalars use `name=value`. Arrays use `name=(...)` with one quoted entry per
value. The [Debstall build options](debstall-builds.md) and
[APT repository recipes](apt-repositories.md#declare-an-apt-repository)
document the fields for each of those workflows.
[Rhino Linux variables reference](https://wiki.rhinolinux.org/dev/pacstall-101/Variables)

## Package identity

| Variable     | Meaning                                |
| ------------ | -------------------------------------- |
| `pkgname`    | Scalar or array · Output name          |
| `pkgbase`    | Scalar · Shared name for split recipes |
| `gives`      | Scalar · Override the Debian name      |
| `pkgver`     | Scalar · Upstream version              |
| `pkgrel`     | Scalar · Recipe revision               |
| `epoch`      | Scalar · Version ordering override     |
| `pkgdesc`    | Scalar · Package description           |
| `url`        | Scalar · Upstream homepage             |
| `bugs`       | Scalar · Bug tracker URI               |
| `license`    | Array · License identifiers            |
| `maintainer` | Array · Maintainer names and email     |
| `repology`   | Array · Update tooling project mapping |

- `pkgname`
  Recipe and default binary package name. Use an array for a split recipe,
  such as `('example' 'example-dev')`.

- `pkgbase`
  Shared recipe name for a split recipe. Use it for the recipe directory and
  filename.

- `gives`
  Override the generated Debian package name while retaining the Debstall
  recipe name.

- `pkgrel`
  Recipe revision, which defaults to `1`. Increment it for changes within
  the same upstream release.

- `epoch`
  Debian version-ordering override. Use a nonnegative integer where an
  older-looking upstream version must sort higher.

- `pkgdesc`
  Short description. Additional lines become the long Debian description.

- `license`
  License identifiers, such as `('MIT')`.

- `maintainer`
  People in the form `'Name <email>'`. The first entry supplies the Debian
  `Maintainer` field.

- `repology`
  Project mapping used by recipe update tooling, such as
  `('project: mesa')`.

## Compatibility and variants

| Variable        | Meaning                                  |
| --------------- | ---------------------------------------- |
| `arch`          | Array · Supported architectures          |
| `compatible`    | Array · Supported releases               |
| `incompatible`  | Array · Excluded releases                |
| `limit_kver`    | Scalar · Kernel version requirement      |
| `multiarch`     | Boolean · Architecture selection prompt  |
| `coinstallable` | Boolean · Native package co-installation |

- `arch`
  Use Debian names such as `('amd64' 'i386')` for architecture-specific
  builds, `('any')` for builds targeting any supported architecture, and
  `('all')` for architecture-independent output.

- `compatible`
  Allow only matching releases, such as
  `('debian:bookworm' 'debian:trixie')`. A release can be identified by
  codename or version number. Patterns such as `debian:*` match all releases
  of a distribution.

- `incompatible`
  Exclude matching releases. Debstall uses this when `compatible` is absent.

- `limit_kver`
  Require a kernel version with a comparison, such as `'>=6.1'`.

- `multiarch`
  Set `false` to suppress the optional foreign-architecture build prompt.

- `coinstallable`
  Set `true` for a native package laid out to support co-installation. See
  [Multiarch packages](debstall-builds.md#multiarch-packages).

Source arrays, checksum arrays and dependency arrays such as `depends` and
`makedepends` accept suffixes for architecture, distribution, codename, or
distribution/codename plus architecture. Matching entries are appended to
the base arrays. Keep each suffixed source array aligned with its matching
checksum array. `gives` also accepts suffixes and uses the first matching
nonempty variant it checks.

```bash
depends=('libc6')
depends_trixie=('libssl3t64')
makedepends_trixie_amd64=('nasm')
```

## Sources and configuration files

| Variable              | Meaning                                |
| --------------------- | -------------------------------------- |
| `source`              | Array · Source URLs or companion files |
| `sha256sums`          | Array · Source checksums               |
| `noextract`           | Array · Archives to leave intact       |
| `nosubmodules`        | Array · Git sources without submodules |
| `backup`              | Array · Debian conffiles               |
| `external_connection` | Boolean · Network access during builds |

- `source`
  URLs or relative companion filenames. Use `filename::URL` to choose a
  download name. Git entries support selectors such as `#tag=v2.4.0` or
  `#commit=REVISION`.

- `sha256sums`
  One checksum per source in corresponding order. The client also recognizes
  `b2sums`, `sha512sums`, `sha384sums`, `sha224sums`, `sha1sums` and
  `md5sums`. Use SHA-256 for new recipes.

- `nosubmodules`
  Git source names for which submodules should be skipped.

- `backup`
  Debian conffiles as package-relative paths, such as
  `('etc/example.conf')`. Use `r:etc/example.conf` when retiring a conffile
  that the new package no longer ships.

- `external_connection`
  Set `true` to allow network access in sandboxed build functions. Prefer
  declaring downloads in `source` so their checksums can be verified.

Debstall accepts `SKIP` as a checksum entry. Use a real digest for a fixed
archive or companion file, including APT signing keys. List companion files
needed by a published clean build in
[`.debstall-files`](maintaining-recipes.md#lay-out-the-recipe).

## Dependencies and Debian relationships

| Variable                          | Meaning                        |
| --------------------------------- | ------------------------------ |
| `depends`                         | Required Debian packages       |
| `makedepends`                     | Build dependencies             |
| `checkdepends`                    | Test dependencies              |
| `pacdeps`                         | Runtime prerequisite recipes   |
| `optdepends`                      | Interactive optional packages  |
| `recommends`                      | Recommended packages           |
| `suggests`                        | Suggested packages             |
| `enhances`                        | Packages this package extends  |
| `provides`                        | Virtual package or interface   |
| `conflicts`                       | Packages that cannot coexist   |
| `breaks`                          | Incompatible package versions  |
| `replaces`                        | Take over files from a package |
| `makeconflicts`, `checkconflicts` | Build and test conflicts       |
| `mask`                            | Block package installation     |

- `depends`
  Required Debian packages. A versioned entry can be written as
  `'libexample>=2.0'`.

- `pacdeps`
  Recipe names for ordinary pacscripts. In a
  [Debian source recipe](debstall-builds.md#rebuild-a-debian-source-package),
  use local paths to runtime prerequisite recipes.

- `optdepends`
  Packages offered during installation. A label can follow the name, as in
  `'ffmpeg: Video export'`.

- `replaces`
  Allows taking over files from another package. Use together with
  `conflicts` when a repository bootstrap package replaces its predecessor.
  Debstall adds a conflict for a replacement entry with no matching break or
  conflict.

- `makeconflicts`, `checkconflicts`
  Build-conflict declarations. The build path processes `checkconflicts`
  when a check function is present, alongside `makeconflicts`.

- `mask`
  Package names that Debstall should block from installation when declared
  by an installed recipe.

These fields are Bash arrays. Use the actual Debian package names for the
target suite.

## Additional control fields

| Variable          | Meaning                                   |
| ----------------- | ----------------------------------------- |
| `priority`        | Scalar · Debian installation priority     |
| `custom_fields`   | Array · Extra Debian control fields       |
| `autodepends`     | Boolean · Detect ELF library dependencies |
| `private_libdirs` | Array · Extra library search paths        |

- `priority`
  Defaults to `optional`. Accepted values also include `standard`,
  `important`, `required` and `essential`. Debstall maps `essential` to
  `Essential: yes` and `Priority: required`.

- `custom_fields`
  Extra Debian control fields as `'Field: value'` entries.

- `autodepends`
  Adds runtime library dependencies detected from staged ELF files.

- `private_libdirs`
  Extra library search locations for `autodepends`, relative to `$srcdir`.

## Variables available during a build

| Name               | Meaning                          |
| ------------------ | -------------------------------- |
| `srcdir`           | Source and build directory       |
| `pkgdir`           | Package staging root             |
| `pacname`          | Current recipe or split output   |
| `CARCH`, `AARCH`   | Debian and Arch architecture     |
| `CDISTRO`, `CDNUM` | Current distribution and release |
| `DISTRO`, `DNUM`   | Base distribution and release    |
| `NCPU`             | Parallel build count             |
| `KVER`             | Detected kernel version          |
| `git_pkgver`       | Revision value for Git recipes   |
| `libdir`           | Architecture-specific lib path   |

- `CARCH`, `AARCH`
  Build architecture in Debian and Arch naming, for example `amd64` and
  `x86_64`.

- `CDISTRO`, `CDNUM`
  Current distribution and release number. For Debian 13, `CDISTRO` is
  `debian:trixie`.

- `DISTRO`, `DNUM`
  Base distribution and release number used for compatibility and suffixed
  declarations.

- `NCPU`
  Configured parallel build count, usable with `make -j"$NCPU"`.

- `libdir`
  Architecture-specific library path, such as `/usr/lib/x86_64-linux-gnu`,
  resolved inside the build environment through `dpkg-architecture` when
  available.

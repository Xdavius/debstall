# Debstall build options

## Clean build environment

By default, `debstall -I` and `debstall -IB` build ordinary recipes in a
fresh Debian chroot. The chroot uses Debian package sources for the target
suite. Use `makedebpkg` for an explicit local build with a
chosen suite, architecture and output directory. The explicit command
supports `amd64` and `i386` on x86-64.
[Prepare a build host](../README.md#clean-builds)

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
  `"mesa_${pkgver}-1.dsc"`.

- Version of the generated packages
  Generate `.SRCINFO` with `makedebpkg --srcinfo RECIPE.pacscript`.
  The builder reads the source name and version from `debian/changelog`
  after applying the recipe patches. Debstall uses those generated values
  to plan upgrades. This runs as a regular user and stops before installing
  build dependencies or compiling binaries. In the recipe repository,
  `scripts/srcinfo.sh write packages/mesa/mesa.pacscript` calls the builder
  automatically for a Debian source recipe.

- `debian_source_patches`
  Patch files relative to the recipe directory. They are applied in order
  before build dependency resolution, with strip level 1.

- `debian_backports`
  Set `true` to make the target release's backports available for dependency
  resolution.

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
[`.debstall-files`](maintaining-recipes.md#lay-out-the-recipe). Mesa
combines these declarations to rebuild for Debian 13 with a patched
toolchain and a selected set of runtime binaries.
[mesa.pacscript](https://github.com/Xdavius/debstall-recipes/blob/main/packages/mesa/mesa.pacscript)

This excerpt shows how the Mesa recipe distinguishes a build-only protocol
dependency from the runtime `libdrm` prerequisite.

```bash
pkgver=26.3.1
compatible=('debian:trixie')
debian_source="mesa_${pkgver}-1.dsc"
debian_backports=true
clean_build_on_disk=true
debian_source_patches=('trixie-toolchain.patch')
pacbuilddeps=(
    'venus-protocol/venus-protocol-backport.pacscript'
    'wayland-protocols/wayland-protocols-backport.pacscript'
)
pacdeps=('libdrm/libdrm-backport.pacscript')
```

From the client checkout with the adjacent recipes repository, use `--check`
to fetch and verify the source, apply patches, and resolve build
dependencies without compiling Mesa itself. Prerequisite recipes declared by
Mesa may still be built in the chroot.

```sh
./makedebpkg --suite trixie --arch amd64 --check \
  ../recipes/packages/mesa/mesa.pacscript
```

Add `--with-debs DIRECTORY` to install trusted local `.deb` prerequisites
for the target architecture before dependency resolution. Drop `--check` and
add `--output ./debs` for a full build. Debstall validates the selected
runtime group against the chroot package sources independently of build-only
prerequisites.

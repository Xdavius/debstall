# Debscript samples

Each directory contains a recipe and any small local companion files required for
validation. Catalog examples are snapshots of recipes from the Debstall catalog.
Illustrative examples use placeholder upstream project URLs and illustrate the
current schema. Replace the upstream URL and project-specific fields before
attempting a real build.

Copy a sample directory when adapting a recipe because `local_files`, patches,
maintainer scripts, repository keys and local descriptors are resolved relative
to the recipe file.

```sh
cp -r /usr/share/makedebpkg/docs/samples/01-git-head ./example
makedebpkg --validate ./example/example-tool.debscript
makedebpkg --plan --suite trixie --arch amd64 ./example/example-tool.debscript
```

The `*.debscript.in` files are incomplete or prospective templates. They need
additional fields or backend support before they can be used as recipes.

See the [Debscript reference](../DEBSCRIPT.md) and [CLI guide](../CLI.md).

## 1. Minimal Git recipe and automatic buildsystem

A repository's HEAD is a floating source. The buildsystem is detected from
its manifests when the engine prepares the checkout. The default revision is 1;
without `pkgver`, a branch or HEAD build receives a version from its commit.

Open [01-git-head/example-tool.debscript](01-git-head/example-tool.debscript).

## 2. Track a development branch with Cargo

The engine builds itself from a named branch, with a specific Cargo source directory
with the core package selected. The branch floats,
so the recipe omits a fixed version and expected digest. This sample focuses on
Cargo packaging. The catalog recipe uses the Makefile to install both the
executable and the complete documentation.

Open [02-cargo-branch/makedebpkg.debscript](02-cargo-branch/makedebpkg.debscript).

[Upstream catalog recipe](https://github.com/Xdavius/debstall-recipes/blob/feat/makedebpkg-rework/packages/makedebpkg/makedebpkg.debscript).

## 3. Track the latest published release

A GitHub release page such as `https://github.com/owner/project/releases/latest`
can be represented by its Git repository and `release = "latest"`. The engine
resolves the published stable release tag, then generates the package version
from that tag when `pkgver` is absent. This selector acquires the Git source.

Open [03-latest-release/example-latest.debscript](03-latest-release/example-latest.debscript).

## 4. Fixed Git tag, patch and udev rule

A pinned tag uses the canonical Git SHA256 digest. The recipe supplies Backports for its compiler, patches the source and installs a local udev rule.

Open [04-fixed-tag/xboxctl.debscript](04-fixed-tag/xboxctl.debscript).

[Upstream catalog recipe](https://github.com/Xdavius/debstall-recipes/blob/feat/makedebpkg-rework/packages/xboxctl-latest/xboxctl-latest.debscript).

## 5. Fixed release with Meson and multiarch

This recipe builds amd64 and i386 with coinstallable libraries. Per-architecture file exceptions retain the matching Vulkan manifests. Meson configure options are literal arguments.

Open [05-meson-multiarch/mangohud.debscript](05-meson-multiarch/mangohud.debscript).

[Upstream catalog recipe](https://github.com/Xdavius/debstall-recipes/blob/feat/makedebpkg-rework/packages/mangohud-latest/mangohud-latest.debscript).

## 6. Pin an exact commit

The `release` field also accepts a full Git commit. Calculate the expected
canonical digest with `makedebpkg --git-sha256 CHECKOUT COMMIT`. This example pins
an actual earlier source commit of the engine.

Open [06-fixed-commit/makedebpkg.debscript](06-fixed-commit/makedebpkg.debscript).

## 7. Makefile, service and local configuration

The Makefile builds and installs files into the staging directory. A Git source
file can supply a systemd unit; a local configuration file can supplement the
installation. The `backup` entry declares the configuration as a conffile.
The example enables the service at boot and leaves immediate startup disabled.
Keep `example.conf` and `postinst` beside the recipe.

Open [07-makefile-systemd/example-service.debscript](07-makefile-systemd/example-service.debscript).

## 8. CMake with split binaries from a shared source

The two outputs are constructed from one tree. Declare how installed paths are
assigned to each binary. Global dependencies apply to both outputs; a per-output
`depends` can refer to another binary from the same recipe.

Open [08-cmake-split/example.debscript](08-cmake-split/example.debscript).

## 9. Autoconf with regeneration and configure arguments

Use this backend for a source containing a `configure` script or Autoconf
inputs. The target's native Autoconf/debhelper tools handle regeneration if
needed. The configure arguments below are examples of upstream options.

Open [09-autoconf/example-autoconf.debscript](09-autoconf/example-autoconf.debscript).

## 10. DKMS kernel module

DKMS packages contain the module sources. The recipe declares which files form the module; compilation for the running kernel is managed by DKMS on the installed system.

Open [10-dkms/it87-dkms.debscript](10-dkms/it87-dkms.debscript).

[Upstream catalog recipe](https://github.com/Xdavius/debstall-recipes/blob/feat/makedebpkg-rework/packages/it87-dkms-git/it87-dkms-git.debscript).

## 11. DKMS with additional firmware and modprobe configuration

A small illustrative DKMS template shows Git file mappings and a local modprobe configuration. The actual Xonedo firmware example is available in the [recipe catalog](https://github.com/Xdavius/debstall-recipes/tree/feat/makedebpkg-rework/packages/xonedo-dkms).

Open [11-dkms-extra-files/example-dkms.debscript](11-dkms-extra-files/example-dkms.debscript).

## 12. Rebuild a named Debian source

The engine acquires the source from the requested Debian suite and uses its
upstream Debian packaging. The build target can be a different suite.

Open [12-debian-source/hello.debscript](12-debian-source/hello.debscript).

## 13. Rebuild a Debian source with local prerequisites

Mesa declares source recipes for a shared build session. `extramakedepends` identifies build prerequisites; `extradepends` identifies runtime prerequisites. Mesa, libdrm, Venus and Wayland Protocols follow Sid through named APT sources and are built for Trixie. `packages` lists the default Mesa graphics outputs. `package.optional.dev`, `.video`, `.opencl` and `.tests` group the other binaries available on amd64 and i386. The libdrm recipe discovers its native outputs automatically and exposes development and test groups. Mesa's bare `extramakedepends` reference to libdrm automatically includes its `dev` group.

See the [optional package group conventions](../DEBSCRIPT.md#optional-package-group-conventions)
for suggested names based on Debian packaging practices.

Open [13-mesa-local-dependencies/mesa.debscript](13-mesa-local-dependencies/mesa.debscript).

[Upstream catalog recipe](https://github.com/Xdavius/debstall-recipes/blob/feat/makedebpkg-rework/packages/mesa/mesa.debscript).

## 14. Local Debian source descriptor (.dsc)

The descriptor is a file beside the recipe. It identifies the source components and their checksums. The declared SHA256 refers to the raw `.dsc` file. No `from` field is needed for a descriptor.

Open [14-local-dsc/libdrm.debscript](14-local-dsc/libdrm.debscript) for a separate pinned descriptor example.

## 15. Remote Debian source descriptor

An HTTPS `.dsc` URL uses the same native Debian source backend. Supply the
ordinary SHA256 of the descriptor bytes. The engine verifies the source
components declared in the descriptor. This illustrative URL requires the
actual descriptor hash before validation or use.
The `.debscript.in` suffix identifies a template requiring a real descriptor SHA256.

Open [15-remote-dsc/example.debscript.in](15-remote-dsc/example.debscript.in).

## 16. Declarative repository package with suite overrides

The package configures an APT repository and a key. The variant provides a different repository URL and key for Bookworm. The repository package is architecture independent while the repository itself can be limited to amd64.

Open [16-repository-variants/nvidia-repo.debscript](16-repository-variants/nvidia-repo.debscript).

[Upstream catalog recipe](https://github.com/Xdavius/debstall-recipes/blob/feat/makedebpkg-rework/packages/nvidia-repo/nvidia-repo.debscript).

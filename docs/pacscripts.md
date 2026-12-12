# Writing pacscripts

A pacscript is a Bash recipe. Debstall can use it to build Debian packages,
rebuild a Debian source package from a `.dsc`, or configure an APT
repository. The shared recipe format follows the upstream guide. The
reference below describes the behavior of this client.
[Rhino Linux Pacscript 101](https://wiki.rhinolinux.org/dev/pacstall-101)

| Reference                          | Covers                            |
| ---------------------------------- | --------------------------------- |
| [Variables][variables]             | Recipe fields and build variables |
| [Functions][functions]             | Build phases and maintainer hooks |
| [Debstall build options][builds]   | Chroots, multiarch and sources    |
| [APT repository recipes][repos]    | Sources, menus and migrations     |
| [Maintaining recipes][maintenance] | Style, testing and publishing     |

## A first recipe

The client includes a self-contained recipe with a local C source. It
declares zlib's development package as a build dependency, links the program
in `build()`, runs it in `check()`, and stages it under `$pkgdir/usr/bin` in
`package()`.
[zlib-probe.pacscript](../tests/fixtures/zlib-probe/zlib-probe.pacscript)

```bash
pkgname=zlib-probe
pkgver=1.0
pkgrel=1
pkgdesc='Exercise the Debstall clean-build environment'
arch=('amd64' 'i386')
maintainer=('Debstall <debstall@example.invalid>')
source=('probe.c')
sha256sums=(
'e02705c987b757eb54d26cec8f8c8287f4d8724fc8cdda62d6b909233ead1b27'
)
makedepends=('zlib1g-dev')
depends=('zlib1g' 'libc6')

build() {
    cc -o "$srcdir/zlib-probe" "$srcdir/probe.c" -lz
}

check() {
    "$srcdir/zlib-probe"
}

package() {
    install -Dm755 "$srcdir/zlib-probe" \
        "$pkgdir/usr/bin/zlib-probe"
}
```

## Build and test locally

From the client checkout, run this smoke build as a regular user with the
clean-build prerequisites installed. The command runs the recipe's tests and
exports a `.deb` to `./debs`.
[Clean-build prerequisites](../README.md#clean-builds)

```sh
./debstall --clean-build --suite trixie --arch amd64 \
  --output ./debs \
  ./tests/fixtures/zlib-probe/zlib-probe.pacscript
```

With an installed Debstall client on Debian, use
`debstall -I ./tests/fixtures/zlib-probe/zlib-probe.pacscript` to test
installation, or
`debstall -IB ./tests/fixtures/zlib-probe/zlib-probe.pacscript` to export
the package to the current directory.

[variables]: pacscript-variables.md
[functions]: pacscript-functions.md
[builds]: debstall-builds.md
[repos]: apt-repositories.md#declare-an-apt-repository
[maintenance]: maintaining-recipes.md

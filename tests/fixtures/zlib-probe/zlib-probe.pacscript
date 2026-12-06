pkgname="zlib-probe"
pkgver="1.0"
pkgrel="1"
pkgdesc="Exercise the Debstall clean-build environment"
arch=("amd64" "i386")
maintainer=("Debstall <debstall@example.invalid>")
makedepends=("zlib1g-dev")
depends=("zlib1g" "libc6")
source=("probe.c")
sha256sums=("e02705c987b757eb54d26cec8f8c8287f4d8724fc8cdda62d6b909233ead1b27")

build() {
    cc -o "$srcdir/zlib-probe" "$srcdir/probe.c" -lz
}

check() {
    "$srcdir/zlib-probe"
}

package() {
    install -Dm755 "$srcdir/zlib-probe" "$pkgdir/usr/bin/zlib-probe"
}

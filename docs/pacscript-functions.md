# Pacscript functions

## Build functions

Debstall runs the defined functions in the order below. Use explicit paths
or start each phase with the required `cd`, because build phases run in
separate shells.
[Rhino Linux functions reference](https://wiki.rhinolinux.org/dev/pacstall-101/Functions)

| Function         | Use                           |
| ---------------- | ----------------------------- |
| `prepare()`      | Patch or configure the source |
| `build()`        | Compile or generate artifacts |
| `check()`        | Run build tests               |
| `package()`      | Stage a single package        |
| `package_NAME()` | Stage one split output        |

- `check()`
  Run tests against the build. `-Nc` skips this function on the regular
  recipe path.

- `package()`
  Stage a single package under `$pkgdir`. Use a staging option such as
  `DESTDIR="$pkgdir"` when the build system supports it.

- `package_NAME()`
  Stage one output of a split recipe. Replace `NAME` with the exact member
  of the `pkgname` array, including hyphens.

A nonzero return from a build function fails the build. Write files into
`$srcdir` during source preparation or compilation and into `$pkgdir` during
packaging. The [zlib recipe](pacscripts.md#a-first-recipe) illustrates all
three phases it needs.

## Split package functions

Set `pkgbase` to the shared recipe name and list the outputs in the
`pkgname` array. Put shared declarations at the top level and use
`package_NAME()` for each output's staging and metadata overrides. Debstall
shares the source build across the outputs.

The following fragment shows two staging functions for a project that
produces the named files under `$srcdir`.

```bash
pkgbase=example
pkgname=('example' 'example-dev')

package_example() {
    pkgdesc='Example command-line tool'
    install -Dm755 "$srcdir/example" \
        "$pkgdir/usr/bin/example"
}

package_example-dev() {
    pkgdesc='Development headers for Example'
    arch=('all')
    install -Dm644 "$srcdir/example.h" \
        "$pkgdir/usr/include/example.h"
}
```

Per-output metadata can include `pkgdesc`, `gives`, `url`, `priority`,
`arch`, `license`, `backup`, `repology`, runtime relationships,
`autodepends`, and `coinstallable`. Regenerate the split `.SRCINFO` after
changing those declarations. To see overrides and exact sibling dependencies
in use, read the historical Rust Pacscript before its Debscript migration.
[rust-bin.pacscript](https://github.com/Xdavius/makedebpkg-recipes/blob/5dcd207032e3ff483a186ae931bd51405b604e0d/packages/rust-bin/rust-bin.pacscript)

## Debian maintainer hooks

Debstall maps recipe hooks to Debian maintainer scripts. They run as part of
package installation, configuration or removal. Use them for system changes
that need to happen during the transaction and make them safe to run again
after an interrupted transaction.
[Rhino Linux maintainer functions](https://wiki.rhinolinux.org/dev/pacstall-101/Functions#maintainer-scripts)

| Recipe function  | Purpose                                       |
| ---------------- | --------------------------------------------- |
| `pre_install()`  | ``preinst`` · Before initial unpacking        |
| `post_install()` | ``postinst`` · Configure initial installation |
| `pre_upgrade()`  | ``preinst`` · Before upgrade unpacking        |
| `post_upgrade()` | ``postinst`` · Configure upgraded package     |
| `pre_remove()`   | ``prerm`` · Before removing files             |
| `post_remove()`  | ``postrm`` · After removing files             |

- `pre_remove()`
  Run before dpkg removes files. dpkg can also invoke this script during
  upgrades.

- `post_remove()`
  Run after removal. dpkg can also invoke this script during upgrades.

For a generated package, Debstall chooses the install or upgrade versions of
`preinst` and `postinst` when it builds the package. It uses the install
hook as a fallback if the corresponding upgrade hook is absent. Package
state at build time matters if an exported `.deb` will later be used for an
upgrade. For a recipe wrapping an upstream `.deb`, Debstall runs install and
upgrade hooks around the APT transaction.

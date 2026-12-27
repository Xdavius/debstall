# makedebpkg

Rust package build engine for Debstall, under development.
The [development plan](plan-lite.md) records the current status, decisions and remaining work.
The [Debscript guide](docs/DEBSCRIPT.md) explains required fields, defaults and backend limits.
See the [installed documentation](docs/README.md) and [sample recipes](docs/samples/README.md).

## Command-line options

Run `makedebpkg --help` to display the available modes and options. Running
`makedebpkg` without arguments also displays help.

```text
makedebpkg [OPTIONS] [--] RECIPE...
makedebpkg --validate [--] RECIPE...
makedebpkg --plan [OPTIONS] [--] RECIPE...
makedebpkg --check-chroots [OPTIONS] [--] RECIPE...
makedebpkg --metadata RECIPE
makedebpkg --shell-metadata RECIPE
makedebpkg --candidate-row RECIPE
makedebpkg --git-sha256 REPOSITORY [COMMIT_OR_REF]
makedebpkg --git-sha512 REPOSITORY [COMMIT_OR_REF]
makedebpkg --help
makedebpkg --version
```

The default mode builds the supplied local `.debscript` recipes and recipe
formats supported by installed translators.
Git recipes can select a build system explicitly or install declared files
directly when it is omitted. Special package types include `dkms`, `repository`,
`binary`, `appimage`, `deb` and `meta`.

| Option                                    | Purpose                                                                           |
| ----------------------------------------- | --------------------------------------------------------------------------------- |
| `--validate`                              | Validate recipes and local files without executing them.                          |
| `--plan`                                  | Show ordered local prerequisites, compatible groups and cache settings.           |
| `--check-chroots`                         | Create, check and remove temporary Debian build environments.                     |
| `--metadata RECIPE`                       | Print the parsed recipe as JSON.                                                  |
| `--shell-metadata RECIPE`                 | Print recipe metadata as shell-escaped assignments.                               |
| `--candidate-row RECIPE`                  | Print one pipe-delimited candidate record for the recipe catalog.                 |
| `--help`, `-h`                            | Display command-line help and the status of the Pacstall component.               |
| `--version`, `-V`                         | Display the engine version.                                                       |
| `--suite SUITE`                           | Select the target Debian suite.                                                   |
| `--arch ARCH`                             | Select an architecture. Repeat for multiple targets.                              |
| `--backports`                             | Enable Backports in the build environments.                                       |
| `--output-dir PATH`                       | Publish below this directory (default `packages`).                                |
| `--print0`                                | Separate published package paths with NUL bytes.                                  |
| `--lintian`                               | Check the built packages and fail on Lintian errors before publication.           |
| `--package NAME`                          | Publish the selected binary and its built runtime dependencies. Repeat as needed. |
| `--optional RECIPE:GROUP`                 | Add a named optional package group to the publication. Repeat as needed.          |
| `--config FILE`                           | Read an explicit TOML configuration file.                                         |
| `--cache-dir PATH`                        | Override the persistent cache directory.                                          |
| `--cache-ttl-hours N`                     | Set metadata validity in hours (default 24, 0 always refreshes).                  |
| `--refresh`                               | Refresh metadata even when the cached metadata is fresh.                          |
| `--git-sha256 REPOSITORY [COMMIT_OR_REF]` | Calculate the canonical Git source SHA256 digest (default HEAD).                  |
| `--git-sha512 REPOSITORY [COMMIT_OR_REF]` | Calculate the canonical Git source SHA512 digest (default HEAD).                  |
| `--`                                      | Treat all subsequent arguments as recipe paths.                                   |

`--validate` and `--plan` perform no downloads and create no chroots.
`--check-chroots` downloads the Debian packages needed for its temporary
checks, without building recipes or installing their build dependencies.
Metadata modes inspect exactly one local recipe and do not execute its phases.
The Git checksum modes operate on a local Git repository.

`--output-dir` and `--print0` apply to builds. `--package` and `--optional` apply to builds and
planning. Other declared outputs are still built and checked. Target,
configuration and cache options apply to builds, planning and chroot checks.
Verified downloads can be reused after a metadata refresh.

## Recipe translators

The core engine reads Debscript. Pacscript compatibility is provided by the
separately installable package `makedebpkg-pacscript`, which provides
`/usr/lib/makedebpkg/plugins/pacscript`.

```sh
make
make COMPONENT=pacscript
make install
make COMPONENT=pacscript install
```

The core discovers translators by recipe extension in
`/usr/lib/makedebpkg/plugins/`. Each executable is named after its extension.
Set `MAKEDEBPKG_TRANSLATOR_DIR` to an explicit directory for development or
a custom installation. The Makefile uses `PLUGIN_DIR` for the installed
plugin directory and the engine’s compiled default. `--help` lists the available recipe formats. A missing translator
produces a diagnostic before any downloads or chroot bootstrap.

The Pacscript plugin contains the Bash parser, PAC-specific metadata, source
selection and generation of Debian packaging. The core retains build planning,
source verification and the isolated Debian build session. The core executable
has no dependency on Tree-sitter. See [the translator protocol](docs/TRANSLATORS.md)
for third-party integrations.

Run `make check` for the core and `make check-all` for the complete workspace.
The separate build recipes track the `makedebpkg-rs` development branch. The
Debstall frontend depends on the Pacscript plugin to support its existing
catalog.

## Build recipes

```sh
makedebpkg --suite trixie --arch amd64 --output-dir ./packages recipe.debscript
```

See the [engine guide](docs/ENGINE.md) for all build backends, caches, systemd,
source acquisition and packaging details. The Makefile and Debian package install
the documentation and sample recipes under `/usr/share/makedebpkg/docs/`,
with an entry point under `/usr/share/doc/makedebpkg/`.

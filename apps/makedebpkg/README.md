# makedebpkg

Rust package build engine for Debstall, under development.
The [backend plan](plan-backend.md) records decisions and remaining work.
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

The default mode builds the supplied local `.debscript` recipes (or `.pacscript`
recipes when the optional Pacstall component is enabled).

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

## Optional Pacstall component

The default Cargo build supports Debscript only. Pacstall compatibility is a
compile-time component, enabled explicitly by the `pacstall` Cargo feature:

```sh
cargo build --locked --release --no-default-features
cargo build --locked --release --no-default-features --features pacstall
make CARGO_FEATURES=pacstall
```

Without this feature, the Bash parser, PAC source acquisition and PAC build
adapter are not compiled. Tree-sitter and its Bash grammar are optional
dependencies and are absent from the core dependency graph. Requests for
`.pacscript` files, including local prerequisites, fail before downloads or
bootstrap with a diagnostic explaining how to enable the component.
`--help` reports whether this executable includes Pacstall support.

The dedicated [Rust engine build recipe](../../../recipes/packages/makedebpkg/makedebpkg.debscript)
uses the Makefile with `CARGO_FEATURES=pacstall` for build, test and install.
The Makefile installs the executable and the complete documentation. The three
phases must select the same features; core-only packages can omit
`CARGO_FEATURES=pacstall` from all three lists. The Debstall
recipe packages the frontend separately. The engine recipe tracks the
`makedebpkg-rs` development branch, with a package version generated from the
resolved commit. Publish the local source changes before building from GitHub.

Run `make check` for the selected `CARGO_FEATURES`, or `make check-all` to test
both the core and Pacstall configurations. Enabling the component also compiles
the C-based Bash grammar; core builds do not compile that grammar.

## Build recipes

```sh
makedebpkg --suite trixie --arch amd64 --output-dir ./packages recipe.debscript
```

See the [engine guide](docs/ENGINE.md) for all build backends, caches, systemd,
source acquisition and packaging details. The Makefile and Debian package install
the documentation and sample recipes under `/usr/share/makedebpkg/docs/`,
with an entry point under `/usr/share/doc/makedebpkg/`.

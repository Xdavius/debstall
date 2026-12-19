# Command-line reference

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
| `--optional RECIPE:GROUP`                 | Add a named optional package group to the publication. Repeat as needed. |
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

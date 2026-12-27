# Managing APT repositories with Debstall

A `-repo` recipe installs a signed APT source and can offer packages from
that source. Debstall tracks the packages you explicitly select under the
repository recipe. APT resolves their dependencies and manages their
upgrades.

## Install and choose packages

When installing the NVIDIA recipe on a supported Debian amd64 system,
choose packages before activating the APT source. Debstall reads temporary,
signed indexes to populate the menu. Press Enter or choose `0` to install
only the source. The recipe offers `nvidia-open`, `cuda-drivers`
and `cuda-toolkit`.
[NVIDIA recipe](https://github.com/Xdavius/makedebpkg-recipes/tree/main/packages/nvidia-repo)

```sh
debstall-sh -I nvidia-repo
debstall-sh --repo-packages nvidia-repo
debstall-sh --repo-packages nvidia-repo cuda-toolkit
debstall-sh -L --groups
```

The second command opens the menu again. The third gives Debstall a package
name directly. You can also specify other package names available from that
same APT repository. Debstall checks that the requested versions are
available from the source declared by the recipe.

For automation, `debstall-sh -IP nvidia-repo` installs the source without
optional selections. Then
`debstall-sh -P --repo-packages nvidia-repo cuda-toolkit` selects the named
package.

Debstall simulates and applies one APT transaction with the repository
package and the chosen packages. The repository package records the
selection in its `X-Debstall-Selected-Packages` control field. APT still
controls whether each selection is installed. Debstall filters out
removed packages when listing groups. A repository upgrade carries
the selection to the replacement package.

## Remove a package or the repository

- `debstall-sh -R cuda-toolkit --dry-run` previews removal of the tracked CUDA toolkit. The recipe and its source stay installed when you remove only that package.
- `debstall-sh -R nvidia-repo --dry-run` previews removal of the repository recipe and its tracked selections.

After checking the proposed APT transaction, repeat the corresponding
command without `--dry-run`.

## Declare an APT repository

| Variable              | Purpose                      |
| --------------------- | ---------------------------- |
| `apt_repo_url`        | Vendor archive URL           |
| `apt_repo_key`        | Signing key filename         |
| `apt_repo_suite`      | Named suites or exact path   |
| `apt_repo_components` | Named suite components       |
| `apt_repo_packages`   | Optional packages and labels |

- `apt_repo_key`
  Downloaded or companion `.gpg` or `.asc` filename referenced in `source`.

- `apt_repo_suite`
  A named suite such as `stable`, several space-separated named suites, or
  an exact path ending in `/`. Exact-path suites are used alone. The default
  is `/`.

- `apt_repo_components`
  Components such as `('main')` for a named suite. Omit for an exact-path
  suite.

- `apt_repo_packages`
  Optional binary package names from the declared archive. Use
  `name: menu description` to add a label.

The recipe generates the repository bootstrap package from these
declarations. Set `clean_build=false`, declare the key and its checksum, and
keep the Debian package name equal to the recipe name. The selected package
names stay as declared. Debstall can translate their menu descriptions
through its gettext catalog when a translation is available.

For example, the NVIDIA archive for Debian 13 can be declared using these Pacscript fields.
The recipe metadata also declares its version, supported Debian releases and
architectures.
[Complete NVIDIA recipe and keyring](https://github.com/Xdavius/makedebpkg-recipes/tree/main/packages/nvidia-repo)

```bash
pkgname=nvidia-repo
clean_build=false

apt_repo_url='https://developer.download.nvidia.com/compute/cuda/repos/debian13/x86_64/'
apt_repo_suite='./'
apt_repo_key='cuda-archive-keyring.gpg'
apt_repo_packages=('nvidia-open: Driver with open kernel modules' 'cuda-toolkit: CUDA development toolkit')

source=("$apt_repo_key")
sha256sums=(
'77f0992eb9dfa444422b86e9857599df03172b2b0f9cf58047bc49ff66034bbe'
)
```

Use the same name ending in `-repo` for the recipe and the generated Debian
package. Debstall writes a `.sources` file with `Signed-By` pointing to the
installed keyring. When shipping the key alongside the recipe, include it in
[`.debstall-files`](maintaining-recipes.md#lay-out-the-recipe).

## Upgrade a repository after upgrading Debian

Update the recipe's distribution compatibility and source settings,
including the keyring if the vendor uses separate keys. NVIDIA declares both
`debian:bookworm` and `debian:trixie`, and selects the corresponding URL and
key using `CDISTRO`. Increment `pkgver` or `pkgrel` and publish the
regenerated metadata to make the new revision discoverable.
[NVIDIA recipe](https://github.com/Xdavius/makedebpkg-recipes/tree/main/packages/nvidia-repo)

On the upgraded Debian system, run `debstall-sh -Lu` to check for a newer
compatible recipe and `debstall-sh -Up` to apply the updates. Debstall updates
repository recipes first, refreshes the APT indexes and then upgrades the
remaining recipes. Existing package selections are carried over.

## Replace an older repository recipe

The NVIDIA recipe declares both `conflicts` and `replaces` for the earlier
`nvidia-cuda-repo` package. With an up-to-date client, run
`debstall-sh -I nvidia-repo` to replace the bootstrap package and move its
tracked package selections to the new group. Debstall simulates the APT
transaction before applying the replacement.
[NVIDIA recipe](https://github.com/Xdavius/makedebpkg-recipes/tree/main/packages/nvidia-repo)

## Fast Forward for Debian 13

```bash
debstall-sh -I debian-fastforward-repo
```

The recipe configures the four Trixie Fast Forward suites, including
Security, Updates and Backports, with `main`, `contrib`, `non-free` and
`non-free-firmware`. It packages the signing key and installs
`/etc/apt/preferences.d/debian-fastforward-repo.pref` with priority `100`
for each suite. The temporary repository preview also loads this preference.
The source and preference files are tracked as dpkg configuration files.

Repository and key details follow the
[Fast Forward installation guide](https://fastforward.debian.net/doc/installation/).

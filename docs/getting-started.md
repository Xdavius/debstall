# Getting started with Debstall

## Install on Debian 13

Run these commands from a Debian terminal. If your development container
runs Arch Linux on a Debian host, open a terminal on the Debian host.

```sh
sudo apt-get update
sudo apt-get install curl ca-certificates
base=https://raw.githubusercontent.com/Xdavius
curl -fL "$base/debstall/main/install.sh" \
  -o install-debstall.sh
sudo bash install-debstall.sh
debstall -V
```

On a fresh installation, Debstall adds its default recipe catalog. If the
installer kept an existing catalog list and you need to add the default one,
run the following command.
[Debstall Recipes](https://github.com/Xdavius/debstall-recipes)

```sh
base=https://raw.githubusercontent.com/Xdavius
debstall -A "$base/debstall-recipes/main"
```

From a local client checkout, use `sudo bash ./install.sh`. Once installed,
run the `debstall` commands below as your regular user.

## Find and install a package

VSCodium is available through an APT repository recipe. The installation
opens a menu where you can choose `codium` or `codium-insiders`.
[Installed APT repositories](apt-repositories.md#install-and-choose-packages)

```sh
debstall -S vscodium
debstall -Si vscodium-repo
debstall -I vscodium-repo
debstall -L --groups
```

| Command                      | Use                         |
| ---------------------------- | --------------------------- |
| `debstall -S NAME`           | Search APT and recipes       |
| `debstall -Si RECIPE`        | Inspect an available recipe |
| `debstall -Ci NAME`          | Inspect installed metadata  |
| `debstall -L`                | List tracked packages       |
| `debstall -L --groups`       | Always list by recipe       |
| `debstall -R NAME --dry-run` | Preview a removal           |
| `debstall -R NAME`           | Remove a package or recipe  |
| `debstall -h`                | Show commands and options   |

- `debstall -Ci NAME`
  Inspect local metadata for an installed package or recipe.

- `debstall -L`
  List tracked packages. A terminal shows them grouped by recipe.

- `debstall -L --groups`
  Show groups even when output is redirected.

Use `debstall -I NAME` to install an APT package or a recipe. If both
sources offer the name, choose one in the terminal or use `apt:NAME`
or `recipe:NAME`, including in scripts. The same prefixes restrict
search and removal. The argument to `-I` can also be the path to a
local `.pacscript`. See
[Writing pacscripts](pacscripts.md#build-and-test-locally) for a sample that
ships with the client.

After a package is built and installed, Debstall publishes its binary
in a signed, local APT archive. APT can reinstall the published version
without rebuilding its recipe. The archive has a lower default priority
than distribution sources. All tracked packages are checked against
dpkg, including after direct `apt remove` and `apt install` operations.

## Update the client and installed recipes

- `debstall -U` updates the client from its configured branch and reports the previous and installed versions. From a client checkout, `debstall -U .` applies that local revision.
- `debstall -Lu` lists APT and recipe updates. `debstall -Up` updates
  repository recipes first, refreshes the APT indexes, then processes
  regular recipes and the remaining APT upgrades.
- APT handles upgrades of the packages selected from an APT repository recipe. Debstall shows their installed versions in `-L`.

## Manage recipe catalogs

Use `debstall -A CATALOG_URL` to add a catalog containing Debstall recipes
and `debstall -Rr CATALOG_URL` to remove it. Vendors' APT package archives
are managed through [APT repository recipes](apt-repositories.md).

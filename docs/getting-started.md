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
debstall-sh -V
```

On a fresh installation, Debstall adds its default recipe catalog. If the
installer kept an existing catalog list and you need to add the default one,
run the following command.
[Debstall Recipes](https://github.com/Xdavius/debstall-recipes)

```sh
base=https://raw.githubusercontent.com/Xdavius
debstall-sh -A "$base/debstall-recipes/main"
```

From a local client checkout, use `sudo bash ./install.sh`. Once installed,
run the `debstall-sh` commands below as your regular user.

## Find and install a package

VSCodium is available through an APT repository recipe. The installation
opens a menu where you can choose `codium` or `codium-insiders`.
[Installed APT repositories](apt-repositories.md#install-and-choose-packages)

```sh
debstall-sh -S vscodium
debstall-sh -Si vscodium-repo
debstall-sh -I vscodium-repo
debstall-sh -L --groups
```

| Command                      | Use                         |
| ---------------------------- | --------------------------- |
| `debstall-sh -S NAME`           | Search recipe catalogs      |
| `debstall-sh -Si RECIPE`        | Inspect an available recipe |
| `debstall-sh -Ci NAME`          | Inspect installed metadata  |
| `debstall-sh -L`                | List tracked packages       |
| `debstall-sh -L --groups`       | Always list by recipe       |
| `debstall-sh -R NAME --dry-run` | Preview a removal           |
| `debstall-sh -R NAME`           | Remove a package or recipe  |
| `debstall-sh -h`                | Show commands and options   |

- `debstall-sh -Ci NAME`
  Inspect local metadata for an installed package or recipe.

- `debstall-sh -L`
  List tracked packages. A terminal shows them grouped by recipe.

- `debstall-sh -L --groups`
  Show groups even when output is redirected.

The argument to `-I` can also be the path to a local `.pacscript`. See
[Writing pacscripts](pacscripts.md#build-and-test-locally) for a sample that
ships with the client.

## Update the client and installed recipes

- `debstall-sh -U` updates the client from its configured branch and reports the previous and installed versions. From a client checkout, `debstall-sh -U .` applies that local revision.
- `debstall-sh -Lu` checks for new versions of tracked recipes. `debstall-sh -Up` applies recipe upgrades, starting with APT repository recipes.
- APT handles upgrades of the packages selected from an APT repository recipe. Debstall shows their installed versions in `-L`.

## Manage recipe catalogs

Use `debstall-sh -A CATALOG_URL` to add a catalog containing Debstall recipes
and `debstall-sh -Rr CATALOG_URL` to remove it. Vendors' APT package archives
are managed through [APT repository recipes](apt-repositories.md).

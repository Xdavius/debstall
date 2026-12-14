# Build the Debstall distribution recipe

On Debian 13, use `dpkg-dev` to stage the recipe and `mmdebstrap`, `uidmap`,
`arch-test`, and `ca-certificates` to build it as a regular user.

```bash
work=$(mktemp -d)
bash packaging/stage-recipe.sh "$work/recipe" 1
bash misc/scripts/clean-build.sh --suite trixie \
    --output "$work/packages" "$work/recipe/debstall.pacscript"
```

The recipe uses the version in the client executable and the revision
passed to the staging script. It produces `python3-debstall` with the
Python library and `debstall-engine`, and `debstall` with the terminal
command, completions, and manuals. Install only `python3-debstall` for
a system that runs another frontend. The terminal package depends on
the matching engine version.

```bash
sudo apt install "$work/packages/"python3-debstall_*_all.deb \
    "$work/packages/"debstall_*_all.deb
```

Use APT to upgrade and remove these packages. Removing the terminal package
allows other frontends to keep using the installed engine. Purging the engine
removes its packaged configuration and preserves tracked recipe metadata
under `/var/lib/debstall`.

To publish the staged recipe in a Debstall catalog, use `packages/debstall`
for the generated `debstall.pacscript`, `.SRCINFO`, `.debstall-files`,
`.dsc`, and source archive. Add `debstall` to `packagelist` for the whole
recipe. APT can install the exported engine package separately. The
`.dsc` provides the SHA-256 checksum of the source archive.

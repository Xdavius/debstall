# Maintaining recipes

## Lay out the recipe

Use `packages/NAME/NAME.pacscript` for a recipe in the makedebpkg Recipes
repository. For a split recipe, `NAME` is its `pkgbase`. Keep the `.SRCINFO`
and companion files beside the pacscript or in subdirectories of that
recipe.

In `.debstall-files`, list the relative paths of companion files needed to
fetch and build the published recipe, one per line. Include patches, source
descriptors, signing keys, helper sources and files needed by nested
prerequisite recipes.
[Mesa manifest](https://github.com/Xdavius/makedebpkg-recipes/blob/main/packages/mesa/.debstall-files)

## Style and source changes

- Put package metadata and dependency arrays before the functions. Quote expanded paths and put long arrays on multiple lines.
- Use Bash functions for changes that belong in a build phase. In `package()`, stage only the intended installed files under `$pkgdir`. [Rhino Linux recipe styling](https://wiki.rhinolinux.org/dev/pacstall-101/Styling)
- Increment `pkgrel` for changes to packaging or repository settings within the same upstream version. On a new upstream version, update `pkgver`, reset `pkgrel` to `1`, and refresh the checksums in source order. [Rhino Linux package maintenance](https://wiki.rhinolinux.org/dev/pacstall-101/Maintaining-a-Package)
- Run `bash -n` on the pacscript, then build it for the declared suite and architecture. For split recipes, review each binary's files and relationships. For `-repo` recipes, test source installation, package selection, and a dry-run removal. [Build a local pacscript](pacscripts.md#build-and-test-locally)

## Regenerate and submit

Run these commands from the root of makedebpkg Recipes after replacing `NAME`
with the actual recipe name.

```sh
./scripts/srcinfo.sh write packages/NAME/NAME.pacscript
./scripts/srcinfo.sh build all
```

Include the pacscript, any changed companion files and their manifest, and
the resulting changes to `.SRCINFO`, `packagelist` and `srclist` in the same
revision. Describe the supported suites and architectures you tested when
submitting the recipe.
[makedebpkg Recipes](https://github.com/Xdavius/makedebpkg-recipes)

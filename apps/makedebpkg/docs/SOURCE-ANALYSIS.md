# Source analysis reference

The following cases are design inputs for the planned URL analysis command
(development plan in the source checkout). The command and the archive, binary, AppImage,
DEB and metapackage modes are future work. The exact generated schema for new
modes remains to be defined.

| Example input URL                                      | Expected inference                                 |
| ------------------------------------------------------ | -------------------------------------------------- |
| `https://github.com/example/tool.git`                  | Git source, `from = "git"`                         |
| `https://github.com/example/tool`                      | Git repository if the project URL is recognized    |
| `https://github.com/example/tool/releases/latest`      | Git source, `release = "latest"`                   |
| `https://github.com/example/tool/releases/tag/v1.2.3`  | Git source, tag or release version                 |
| `https://github.com/example/tool/commit/FULL_HASH`     | Git source, fixed commit, expected digest required |
| `https://github.com/example/tool/tree/develop`         | Git tree reference, check branch/tag ambiguity     |
| `https://example.org/tool-1.2.3.tar.gz`                | Archive, possible version, source/binary undecided |
| `https://example.org/tool-1.2.3-linux-x86_64.tar.xz`   | Archive, possible version and amd64 architecture   |
| `https://example.org/tool-1.2.3.zip?download=1`        | ZIP archive despite the URL query                  |
| `https://example.org/tool_1.2.3-1_amd64.deb`           | `type = "deb"`, possible version and architecture  |
| `https://example.org/tool-1.2.3-x86_64.AppImage`       | `type = "appimage"`, possible amd64 architecture   |
| `https://example.org/tool_1.2.3-1.dsc`                 | Debian source descriptor, SHA256 required          |

A page for a published release and a downloadable release asset are two
separate inputs. For `…/releases/download/TAG/FILENAME`, retain the asset URL and
infer the artifact mode from its filename. Determine the version, architecture,
name and checksum from reliable metadata when available. Leave uncertain fields
as placeholders for the maintainer to complete.

### Example of a future AppImage template

The GOverlay 2.0 AppImage is a release asset. Its URL, name, architecture and
checksum give a starting point for a declarative AppImage recipe. The active
[GOverlay catalog recipe](https://github.com/Xdavius/debstall-recipes/blob/feat/makedebpkg-rework/packages/goverlay-latest-deb/goverlay-latest-deb.debscript)
now follows the upstream Debian release assets.

[AppImage template](samples/future/appimage.debscript.in).

The expected digest in the sample should come from verified source metadata or
the downloaded artifact. The AppImage backend will define extraction, file installation and
launcher metadata.

### Example of a future archive and binary template

A precompiled archive may contain executables, libraries and data. A compressed
source release may use one of the existing build backends instead. The suffix
alone identifies the archive format; metadata or inspection may resolve which
case applies. The planned `buildsystem = "none"` will support direct file
packaging with declared installation mappings. A metapackage will instead
declare its package relationships when its dedicated mode is implemented.

Additional prospective sample files.

- [Source archive](samples/future/source-archive.debscript.in).
- [Precompiled archive](samples/future/binary-archive.debscript.in).
- [Upstream Debian binary](samples/future/deb.debscript.in).

### Template validation

The future command should emit a readable starting point, with diagnostics on
stderr. Selectors, source fields and detected values can be tested against the
existing validation and metadata interfaces. Templates containing unknown
fields should clearly identify what must be completed before building.

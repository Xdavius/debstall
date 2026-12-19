# Recipe translator protocol

A translator is a private executable named after its recipe extension,
installed in `/usr/lib/makedebpkg/plugins/`. For example, Pacscript is installed
as `/usr/lib/makedebpkg/plugins/pacscript`. Extensions use lowercase ASCII
letters, digits and hyphens. Debscript is built into the engine.

The engine discovers plugins exclusively in its configured plugin directory.
`MAKEDEBPKG_TRANSLATOR_DIR` overrides that location for a development or
custom installation. The Makefile accepts `PLUGIN_DIR` to configure the
installed location and the engine’s compiled default.

Pacscript is implemented in the Cargo workspace at `plugins/pacscript`. A
third-party translator can use any language. Install its executable and use the
same protocol.

## Protocol version 1

Each invocation reads one JSON request from standard input until EOF and returns
one JSON response on standard output. Send diagnostics on standard error or use
the error response. An unsupported protocol version must be rejected.

```json
{"version":1,"operation":{"kind":"translate","path":"example.foo","text":"..."}}
```

The three operations are:

| Operation | Input | Successful result |
| --- | --- | --- |
| `translate` | `path`, `text` | `recipe` |
| `resolve` | `recipe`, `suite`, `architecture` | `recipe` |
| `prepare` | `recipe`, `destination`, `inputs`, `suite`, `architecture`, `cache`, `ttl_seconds`, `refresh` | `packaging` |

Responses use the envelope below.

```json
{"version":1,"result":{"kind":"error","data":"Invalid recipe"}}
```

For success, set `kind` to `recipe` or `packaging`, and return the corresponding
JSON object as `data`. The Rust types in `src/translator.rs`,
`src/debscript.rs` and `src/packaging.rs` define the complete schema.
The Pacscript implementation provides a working example.

## Recipe and source contract

Return the common recipe model, with the appropriate package names, version,
dependencies, architecture and target. Include `translation.format` with the
extension and `translation.state` with the translator's opaque JSON state.
The engine validates the common recipe and uses it to plan mixed-format
dependency graphs. Translate and resolve must be deterministic and must not run
recipe commands. Resolve selects the target-specific variants.

Declare local inputs in `translation.local_sources`. They are copied into a
private snapshot by the engine before preparation. Declare remote HTTPS files
and their optional SHA256/SHA512 checksums in `translation.sources`, together
with their filename and optional extraction directory. Git checkout entries
declare the expected source directory. The engine handles remote file
acquisition, checksum verification, extraction and Git LFS in the target.

Prepare runs under the invoking user's account, before privileged build
execution. It must create `destination/source/src` for the source inputs and
`destination/source/debian` for native Debian packaging. It may prepare Git
checkouts in `source/src` using the supplied cache and write the
`.makedebpkg-git.json` manifest in `source`. Local files must be read from the
supplied input snapshots. Return the generated packaging metadata, including
the source name, version and binary names.

The engine imports the resulting bundle into the isolated Debian target. It
installs build dependencies, acquires the declared remaining sources, runs the
native Debian build, and validates the produced packages. Recipe phases belong
in the generated Debian rules and run as the isolated build user. The
translator is an installed executable trusted by the invoking user. It runs on
the host during translation and preparation.

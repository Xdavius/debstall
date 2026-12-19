# makedebpkg documentation

`makedebpkg` builds local Debscript recipes into Debian packages. Pacscript
translation is available through the separately installed `makedebpkg-pacscript` plugin.

- [CLI reference](CLI.md) — commands, modes and options.
- [Recipe translator protocol](TRANSLATORS.md) — external plugin interface.
- [Debscript reference](DEBSCRIPT.md) — supported fields and defaults.
- [Build engine guide](ENGINE.md) — source acquisition, buildsystems, packaging,
  native Debian tools, chroots, caches and Pacscript translation.
- [Sample recipes](samples/README.md) — complete recipe files and companion inputs.
- [Source analysis reference](SOURCE-ANALYSIS.md) — future URL-to-template cases.
- [Example configuration](samples/config.example.toml).

To inspect a sample, run `makedebpkg --validate PATH`. To inspect its build plan,
use `makedebpkg --plan --suite trixie --arch amd64 PATH`. See each example for
its source and any required companion files.

These files are installed in `/usr/share/makedebpkg/docs/`, with an entry point
under `/usr/share/doc/makedebpkg/`. The sample files can
be copied to a writable project directory and adapted to a real upstream project.

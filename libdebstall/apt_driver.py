# SPDX-License-Identifier: GPL-3.0-or-later
"""Private apt-pkg entry point for the Debian build environment."""

import argparse
from contextlib import nullcontext
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from libdebstall.apt_backend import _prepared_cache, _preview, apt_lists_path, update_indexes


def main() -> int:
    import apt
    import apt_pkg
    from apt.debfile import DscSrcPackage
    from apt.progress.base import AcquireProgress, InstallProgress

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--simulate", action="store_true")
    parser.add_argument("--no-remove", action="store_true")
    parser.add_argument("--no-install-recommends", action="store_true")
    parser.add_argument("--status")
    parser.add_argument("--sourceparts")
    parser.add_argument("--release")
    parser.add_argument("operation", choices=("update", "lists-path", "available", "install", "build-dep"))
    parser.add_argument("inputs", nargs="*")
    args = parser.parse_args()
    if args.status and not args.simulate:
        raise ValueError("An alternate dpkg status is restricted to simulation.")
    for key, value in (
        ("Dir::State::status", args.status), ("Dir::Etc::sourceparts", args.sourceparts),
        ("APT::Default-Release", args.release),
    ):
        if value:
            apt_pkg.config.set(key, value)
    if args.no_install_recommends:
        apt_pkg.config.set("APT::Install-Recommends", "false")
    if args.operation == "update":
        update_indexes()
        return 0
    if args.operation == "lists-path":
        print(apt_lists_path())
        return 0
    if args.operation == "available":
        with apt.Cache() as cache:
            return 0 if all(name in cache and cache[name].candidate for name in args.inputs) else 1
    if args.operation == "install":
        inputs = tuple(str(Path(item).resolve()) if item.endswith(".deb") else item for item in args.inputs)
        planned = _prepared_cache(("install", *inputs))
    else:
        if len(args.inputs) != 1:
            raise ValueError("Provide one Debian source control file.")
        planned = apt.Cache()
    with nullcontext() if args.simulate else apt_pkg.SystemLock(), planned as cache:
        if args.operation == "build-dep":
            source = DscSrcPackage(args.inputs[0], cache)
            for tag, relations in (("Build-Depends-Arch", source.depends), ("Build-Conflicts-Arch", source.conflicts)):
                entry = source._sections.get(tag)
                if entry:
                    relations.extend(apt_pkg.parse_src_depends(entry))
            if not source.check() or cache.broken_count:
                raise ValueError(f"Unresolved build dependencies for {source.pkgname}: {source._failure_string}")
        if args.no_remove and any(package.marked_delete for package in cache.get_changes()):
            raise ValueError("APT would remove packages.")
        print(_preview(cache), end="", flush=True)
        if args.simulate or not cache.get_changes():
            return 0
        with InstallProgress() as progress:
            return 0 if cache.commit(AcquireProgress(), progress, allow_unauthenticated=False) else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, SystemError, ImportError) as error:
        print(error, file=sys.stderr)
        sys.exit(1)

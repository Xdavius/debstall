# SPDX-License-Identifier: GPL-3.0-or-later
"""APT package transactions through python-apt and apt-pkg."""

from collections.abc import Iterator
from contextlib import contextmanager
from hashlib import file_digest
import json
import os
from pathlib import Path
import re
import shutil
from stat import S_ISREG
import sys
from tempfile import TemporaryDirectory
from typing import Any
from urllib.parse import unquote, urlsplit


_SPEC = re.compile(r"[a-z0-9][a-z0-9+.-]*(?::[a-z0-9][a-z0-9-]*)?")
_VERSION = re.compile(r"[0-9][a-zA-Z0-9:.+~_-]*")
_OPTIONS = {"--no-remove", "--reinstall", "--allow-downgrades", "--allow-remove-essential"}
STALE = 75


def _arguments(arguments: tuple[str, ...]) -> tuple[set[str], str, tuple[str, ...]]:
    options: set[str] = set()
    operands = list(arguments)
    while operands and operands[0] in _OPTIONS:
        options.add(operands.pop(0))
    if operands == ["upgrade"] and options == {"--no-remove"}:
        return options, "upgrade", ()
    if len(operands) < 2 or operands[0] not in ("install", "remove", "purge"):
        raise ValueError("Invalid APT transaction.")
    operation = operands.pop(0)
    if operation != "install" and options - {"--allow-remove-essential"}:
        raise ValueError("Invalid APT removal options.")
    if operation == "install" and "--allow-remove-essential" in options:
        raise ValueError("Invalid APT installation options.")
    for operand in operands:
        spec, separator, version = operand.partition("=")
        if not _SPEC.fullmatch(spec) or (
            separator and (operation != "install" or not _VERSION.fullmatch(version))
        ):
            raise ValueError(f"Invalid APT package selection: {operand}")
    if "--allow-downgrades" in options and any("=" not in operand for operand in operands):
        raise ValueError("APT downgrades require explicit versions.")
    return options, operation, tuple(operands)


def _select(cache: Any, arguments: tuple[str, ...]) -> None:
    import apt_pkg

    options, operation, operands = _arguments(arguments)
    if operation == "upgrade":
        cache.upgrade()
    elif operation in ("remove", "purge"):
        for operand in operands:
            if operand not in cache or not cache[operand].is_installed and operation != "purge":
                raise ValueError(f"APT package is not installed: {operand}")
            cache[operand].mark_delete(purge=operation == "purge")
    else:
        selected = {}
        for operand in operands:
            spec, _, version = operand.partition("=")
            if spec not in cache:
                raise ValueError(f"APT package is unavailable: {spec}")
            package = cache[spec]
            candidate = package.versions.get(version) if version else package.candidate
            if candidate is None:
                raise ValueError(f"APT version is unavailable: {operand}")
            if package.installed and apt_pkg.version_compare(candidate.version, package.installed.version) < 0:
                if "--allow-downgrades" not in options:
                    raise ValueError(f"APT would downgrade {spec}.")
            package.candidate = candidate
            selected[spec] = candidate.version
        for spec in selected:
            package = cache[spec]
            package.mark_install()
            if "--reinstall" in options and package.installed and package.installed.version == selected[spec]:
                cache._depcache.set_reinstall(package._pkg, True)
        for spec, version in selected.items():
            package = cache[spec]
            if package.marked_delete or not package.candidate or package.candidate.version != version:
                raise ValueError(f"APT could not preserve the requested version of {spec}.")
            if not (package.marked_install or package.marked_upgrade or package.marked_downgrade
                    or package.marked_reinstall or (package.installed and package.installed.version == version)):
                raise ValueError(f"APT could not select {spec}={version}.")
    if cache.broken_count:
        raise ValueError("APT could not resolve the transaction.")
    for package in cache.get_changes():
        if package.marked_delete and package.essential and "--allow-remove-essential" not in options:
            raise ValueError(f"APT would remove an essential package: {package.fullname}")
        if package._pkg.selected_state == apt_pkg.SELSTATE_HOLD:
            raise ValueError(f"APT would change a held package: {package.fullname}")


def _preview(cache: Any) -> str:
    lines = []
    for package in sorted(cache.get_changes(), key=lambda item: item.fullname):
        name = package._pkg.get_fullname(pretty=True)
        installed = f" [{package.installed.version}]" if package.installed else ""
        if package.marked_delete:
            lines.append(f"Remv {name}{installed}")
        else:
            candidate = package.candidate
            origins = ", ".join(sorted({
                origin.origin or origin.site or origin.archive for origin in candidate.origins
                if origin.origin or origin.site or origin.archive
            }))
            label = f" {origins}" if origins else ""
            lines.append(f"Inst {name}{installed} ({candidate.version}{label} [{candidate.architecture}])")
    return "".join(f"{line}\n" for line in lines)


def _stage_local(artifacts: tuple[str, ...], area: Path, expected: dict[str, str]) -> dict[str, tuple[str, str]]:
    import apt_inst
    import apt_pkg

    records = []
    staged: dict[str, tuple[str, str]] = {}
    for number, name in enumerate(dict.fromkeys(artifacts)):
        file = area / f"{number}.deb"
        fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as source, file.open("w+b") as output:
            if not S_ISREG(os.fstat(source.fileno()).st_mode):
                raise ValueError(f"Invalid APT artifact: {name}")
            shutil.copyfileobj(source, output)
            output.seek(0)
            digest = file_digest(output, "sha256").hexdigest()
        if name in expected and digest != expected[name]:
            raise ValueError(f"APT artifact changed after approval: {name}")
        file.chmod(0o644)
        control = apt_inst.DebFile(str(file)).control.extractdata("control").decode("utf-8")
        tags = apt_pkg.TagSection(control)
        spec = tags["Package"] if tags["Architecture"] == "all" else f'{tags["Package"]}:{tags["Architecture"]}'
        target = f'{spec}={tags["Version"]}'
        if any(tag in tags for tag in ("Filename", "Size", "SHA256")):
            raise ValueError(f"Binary control fields conflict with the APT index: {name}")
        if any(existing == target for existing, _ in staged.values()):
            raise ValueError(f"Duplicate APT artifact version: {target}")
        staged[name] = target, str(file)
        records.append(f"{control.strip()}\nFilename: ./{file.name}\nSize: {file.stat().st_size}\nSHA256: {digest}")
    index = area / "Packages"
    index.write_text("\n\n".join(records) + "\n\n", encoding="utf-8")
    index.chmod(0o644)
    return staged


@contextmanager
def _prepared_cache(arguments: tuple[str, ...], expected: dict[str, str] | None = None) -> Iterator[Any]:
    import apt
    import apt_pkg

    artifacts = tuple(operand for operand in arguments if operand.startswith("/") and operand.endswith(".deb"))
    if not artifacts:
        with apt.Cache() as cache:
            _select(cache, arguments)
            yield cache
        return

    # Debian 13's SourceList binding has no volatile-file API. Give APT a
    # private source containing only the explicitly supplied, copied artifacts.
    with TemporaryDirectory(prefix="debstall-apt-", dir="/tmp") as directory:
        area = Path(directory)
        area.chmod(0o755)
        staged = _stage_local(artifacts, area, expected or {})
        local = area / "local.list"
        local_line = f"deb [trusted=yes] {area.as_uri()} ./\n"
        local.write_text(local_line, encoding="utf-8")
        source_option = "Dir::Etc::sourcelist"
        lists_option = "Dir::State::Lists"
        options = {key: apt_pkg.config.find(key) for key in (source_option, lists_option, "Dir::Cache::pkgcache")}
        combined = area / "sources.list"
        system_sources = Path(apt_pkg.config.find_file(source_option))
        existing_sources = system_sources.read_text(encoding="utf-8") if system_sources.is_file() else ""
        combined.write_text(local_line + existing_sources, encoding="utf-8")
        system_lists = Path(apt_pkg.config.find_dir(lists_option))
        lists = area / "lists"
        lists.mkdir(mode=0o755)
        for path in system_lists.iterdir():
            if path.name != "lock" and path.is_file():
                (lists / path.name).symlink_to(path)
        apt_pkg.config.set(source_option, str(combined))
        apt_pkg.config.set(lists_option, str(lists))
        try:
            with apt.Cache(memonly=True) as cache:
                cache.update(sources_list=str(local))
                cache.open()
                selected = tuple(staged[operand][0] if operand in staged else operand for operand in arguments)
                _select(cache, selected)
                for target, filename in staged.values():
                    candidate = cache[target.split("=", 1)[0]].candidate
                    if not candidate or not candidate.uris or (
                        Path(unquote(urlsplit(candidate.uris[0]).path)) != Path(filename)
                    ):
                        raise ValueError(f"APT did not select the supplied file for {target}.")
                yield cache
        finally:
            for key, value in options.items():
                apt_pkg.config.set(key, value)


def preview_apt(arguments: tuple[str, ...]) -> str:
    with _prepared_cache(arguments) as cache:
        return _preview(cache)


def update_indexes(sources: Path | None = None) -> None:
    import apt
    import apt_pkg

    option = "APT::Update::Error-Mode"
    previous = apt_pkg.config.find(option)
    apt_pkg.config.set(option, "any")
    try:
        with apt.Cache() as cache:
            cache.update(sources_list=str(sources) if sources is not None else None)
    finally:
        apt_pkg.config.clear(option)
        if previous:
            apt_pkg.config.set(option, previous)


def apt_lists_path() -> Path:
    import apt_pkg

    apt_pkg.init_config()
    return Path(apt_pkg.config.find_dir("Dir::State::Lists"))


def mark_auto(spec: str) -> None:
    import apt
    import apt_pkg

    if not _SPEC.fullmatch(spec):
        raise ValueError("Invalid package name.")
    with apt_pkg.SystemLock(), apt.Cache() as cache:
        cache[spec].mark_auto()


def _commit_apt(arguments: tuple[str, ...], preview: str, artifacts: dict[str, str]) -> int:
    import apt_pkg
    from apt.progress.base import AcquireProgress, InstallProgress

    apt_pkg.config.set("DPkg::Options::", "--force-confdef")
    apt_pkg.config.set("DPkg::Options::", "--force-confold")
    # Importing apt initializes apt-pkg before obtaining the package manager lock.
    import apt

    with apt_pkg.SystemLock(), _prepared_cache(arguments, artifacts) as cache:
        if _preview(cache) != preview:
            return STALE
        if "--no-remove" in arguments and any(package.marked_delete for package in cache.get_changes()):
            raise ValueError("APT would remove packages.")
        if not cache.get_changes():
            return 0
        with InstallProgress() as progress:
            return 0 if cache.commit(AcquireProgress(), progress, allow_unauthenticated=False) else 1


if __name__ == "__main__":
    try:
        command = json.load(sys.stdin)
        sys.exit(_commit_apt(tuple(command["arguments"]), command["preview"], command.get("artifacts", {})))
    except (OSError, SystemError, ValueError, ImportError) as error:
        print(error, file=sys.stderr)
        sys.exit(1)

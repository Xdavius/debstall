# SPDX-License-Identifier: GPL-3.0-or-later
"""Persist verified package groups and resume an interrupted write."""

from collections.abc import Iterator, Mapping
from contextlib import contextmanager
import fcntl
import json
import os
from pathlib import Path
import re
import subprocess
from tempfile import NamedTemporaryFile

from .execution import unverified_installations


_NAME = re.compile(r"[a-z0-9][a-z0-9+.-]*")
_PENDING = ".debstall-pending.json"


@contextmanager
def _metadata_lock(directory: Path) -> Iterator[None]:
    directory.mkdir(parents=True, exist_ok=True)
    fd = os.open(directory / ".debstall-state.lock", os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, "wb") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def _sync(directory: Path) -> None:
    fd = os.open(directory, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def _write(path: Path, text: str, mode: int = 0o644) -> None:
    temporary = None
    try:
        with NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent, prefix=".debstall.", delete=False) as stream:
            temporary = Path(stream.name)
            os.fchmod(stream.fileno(), mode)
            stream.write(text)
            stream.flush()
            os.fsync(stream.fileno())
        temporary.replace(path)
        _sync(path.parent)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def _recover(directory: Path) -> bool:
    pending = directory / _PENDING
    if not (pending.exists() or pending.is_symlink()):
        return True
    if pending.is_symlink():
        raise ValueError(f"Invalid pending transaction: {pending}")
    journal = json.loads(pending.read_text())
    records: dict[str, str] = journal["records"]
    if not records or any(not _NAME.fullmatch(name) or not isinstance(text, str) for name, text in records.items()):
        raise ValueError(f"Invalid records in pending transaction: {pending}")
    targets = journal["targets"]
    verified = not unverified_installations(targets)
    if not verified:
        # APT may have changed the state since the interrupted write. Discard
        # only records written by this journal and still carrying its contents.
        for name, body in records.items():
            entry = directory / name
            if entry.is_file() and not entry.is_symlink() and entry.read_text() == body:
                entry.unlink()
    else:
        for name, body in records.items():
            _write(directory / name, body)
    pending.unlink()
    _sync(directory)
    return verified


def write_records(directory: Path, records: Mapping[str, str], targets: tuple[str, ...] = ()) -> None:
    """Commit a batch of records only after dpkg confirms all expected artifacts."""
    if not records or any(not _NAME.fullmatch(name) for name in records):
        raise ValueError("Invalid metadata record name.")
    with _metadata_lock(directory):
        _recover(directory)
        _commit(directory, records, targets)


def _commit(directory: Path, records: Mapping[str, str], targets: tuple[str, ...]) -> None:
    missing = unverified_installations(targets)
    if missing:
        raise ValueError(f"Could not confirm installation of {', '.join(missing)}")
    journal = {"targets": targets, "records": dict(records)}
    _write(directory / _PENDING, json.dumps(journal), 0o600)
    # Verification in recovery also protects a resumed transaction after a reboot.
    if not _recover(directory):
        raise ValueError("Installed packages changed while writing Debstall metadata.")


def record_group(directory: Path, kind: str, group: str, origin: str, targets: tuple[str, ...]) -> None:
    if kind not in ("repo", "clean") or not _NAME.fullmatch(group):
        raise ValueError("Invalid metadata group.")
    if any(character in origin for character in ('"', '\\', '$', '`', '\r', '\n')):
        raise ValueError("Invalid metadata origin.")
    records: dict[str, str] = {}
    for target in targets:
        spec, version = target.split("=", 1)
        name, architecture = spec.split(":", 1)
        record = f'_name="{name}"\n_pkgbase="{group}"\n_gives="{name}"\n_version="{version}"\n'
        if kind == "repo":
            record += f'_apt_repo_arch="{architecture}"\n_apt_repo_uri="{origin}"\n'
        else:
            record += '_debian_source_group="true"\n'
            if origin:
                record += f'_remoterepo="{origin.rstrip("/")}"\n'
        records[name] = record
    write_records(directory, records, targets)


def remove_records(directory: Path, names: tuple[str, ...], preferences: Path,
                   restored: tuple[str, ...] = ()) -> None:
    from . import list_installed

    if any(not _NAME.fullmatch(name) for name in names):
        raise ValueError("Invalid metadata record name.")
    with _metadata_lock(directory):
        _recover(directory)
        targets = tuple(target if ":" in target.partition("=")[0] else target.replace("=", ":all=", 1)
                        for target in restored)
        missing = unverified_installations(targets)
        if missing:
            raise ValueError(f"Could not confirm restoration of {', '.join(missing)}")
        active = {
            package.metadata_name
            for group in list_installed(directory)
            for package in group.packages
            if f"{package.spec}={package.version}" not in restored
        }
        for name in names:
            if name not in active:
                (preferences / f"{name.replace('.', '-')}-pin").unlink(missing_ok=True)
                (directory / name).unlink(missing_ok=True)
        _sync(directory)


def set_recipe_hold(directory: Path, name: str, held: bool) -> None:
    if not _NAME.fullmatch(name):
        raise ValueError("Invalid metadata record name.")
    with _metadata_lock(directory):
        _recover(directory)
        path = directory / name
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"No metadata for {name}.")
        lines = [line for line in path.read_text().splitlines() if not line.startswith("_upgrade=")]
        if held:
            lines.append("_upgrade=false")
        _write(path, "\n".join(lines) + "\n")


def reassign_repo_members(directory: Path, recipe: str, replaced: tuple[str, ...]) -> None:
    from . import list_installed

    if not _NAME.fullmatch(recipe) or not recipe.endswith("-repo"):
        raise ValueError("Invalid metadata group.")
    previous = {name for name in replaced if _NAME.fullmatch(name) and name.endswith("-repo") and name != recipe}
    if not previous:
        return
    with _metadata_lock(directory):
        _recover(directory)
        records: dict[str, str] = {}
        targets = set()
        for group in list_installed(directory):
            if group.name not in previous:
                continue
            status = subprocess.run(
                ["dpkg-query", "-W", "-f=${db:Status-Status}", "--", group.name],
                capture_output=True, text=True,
            )
            if status.stdout.strip() == "installed":
                continue
            for package in group.packages:
                entry = directory / package.metadata_name
                if entry.is_symlink() or not entry.is_file():
                    continue
                content = entry.read_text()
                if not any(line.startswith("_apt_repo_uri=") for line in content.splitlines()):
                    continue
                records[package.metadata_name] = content.replace(
                    f'\n_pkgbase="{group.name}"\n', f'\n_pkgbase="{recipe}"\n', 1,
                )
                targets.add(f"{package.name}:{package.architecture}={package.version}")
        if records:
            _commit(directory, records, tuple(sorted(targets)))

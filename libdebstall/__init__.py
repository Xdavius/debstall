# SPDX-License-Identifier: GPL-3.0-or-later
"""Read-only inventory and recipe catalogs for Debstall."""

from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path
import re
import shlex
import subprocess

from .catalog import CatalogFailure as CatalogFailure
from .catalog import RecipeDetails as RecipeDetails
from .catalog import RecipeMatch as RecipeMatch
from .catalog import SearchResult as SearchResult
from .catalog import get_recipe_details as get_recipe_details
from .catalog import search as search


_PACKAGE = re.compile(r"[a-z0-9][a-z0-9+.-]*")
_VERSION = re.compile(r"[0-9][a-zA-Z0-9:.+~_-]*")
_ARCHITECTURE = re.compile(r"[a-z0-9][a-z0-9-]*")
_DPKG_FORMAT = r"${Package}\t${Architecture}\t${Version}\t${db:Status-Status}\n"


@dataclass(frozen=True)
class InstalledPackage:
    metadata_name: str
    name: str
    architecture: str
    version: str

    @property
    def spec(self) -> str:
        if self.architecture == "all":
            return self.name
        return f"{self.name}:{self.architecture}"


@dataclass(frozen=True)
class InstalledGroup:
    name: str
    packages: tuple[InstalledPackage, ...]


@dataclass(frozen=True)
class _Metadata:
    name: str
    group: str
    binary: str
    version: str
    tracked_architecture: str


def _read_metadata(metadata_dir: Path) -> list[_Metadata]:
    records: list[_Metadata] = []
    try:
        entries = sorted(metadata_dir.iterdir())
    except (FileNotFoundError, NotADirectoryError):
        return records

    for entry in entries:
        if entry.name.startswith("."):
            continue
        if entry.is_symlink() or not entry.is_file():
            continue
        try:
            lines = entry.read_text(encoding="utf-8", errors="surrogateescape").split("\n")
        except FileNotFoundError:
            continue
        fields = {}
        for line in lines:
            key, _, value = line.partition("=")
            if len(value) >= 2 and value.startswith('"') and value.endswith('"'):
                fields[key] = value[1:-1]

        name = fields.get("_name", "")
        group = fields.get("_pkgbase") or name
        binary = fields.get("_gives") or name
        version = fields.get("_version", "")
        architecture = fields.get("_apt_repo_arch", "")
        if (
            name == entry.name
            and all(_PACKAGE.fullmatch(field) for field in (name, group, binary))
            and _VERSION.fullmatch(version)
            and (not architecture or _ARCHITECTURE.fullmatch(architecture))
        ):
            records.append(_Metadata(name, group, binary, version, architecture))
    return records


def _installed_groups(records: list[_Metadata], *, match_version: bool = True) -> tuple[InstalledGroup, ...]:
    if not records:
        return ()
    result = subprocess.run(
        ["dpkg-query", "-W", f"-f={_DPKG_FORMAT}"],
        check=True,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    installed: dict[str, dict[str, str]] = defaultdict(dict)
    for line in result.stdout.splitlines():
        name, architecture, version, status = line.split("\t")
        if status == "installed":
            installed[name][architecture] = version

    groups: dict[str, set[InstalledPackage]] = defaultdict(set)
    for record in records:
        for architecture, live_version in installed[record.binary].items():
            if record.tracked_architecture and architecture != record.tracked_architecture:
                continue
            if not record.tracked_architecture and match_version and live_version != record.version:
                continue
            groups[record.group].add(
                InstalledPackage(record.name, record.binary, architecture, live_version)
            )

    return tuple(
        InstalledGroup(
            name,
            tuple(sorted(packages, key=lambda p: (p.metadata_name, p.spec, p.version))),
        )
        for name, packages in sorted(groups.items())
    )


def list_installed(metadata_dir: Path) -> tuple[InstalledGroup, ...]:
    """Return tracked recipe groups corroborated by the current dpkg state."""
    return _installed_groups(_read_metadata(metadata_dir))


def list_metadata_names(metadata_dir: Path) -> tuple[str, ...]:
    """Return tracked recipe identifiers whose binaries are still installed."""
    names = {
        package.metadata_name
        for group in _installed_groups(_read_metadata(metadata_dir), match_version=False)
        for package in group.packages
    }
    return tuple(sorted(names))


_MASK_ARRAY = re.compile(r"(?:declare\s+-[a-zA-Z]+\s+)?_mask=\((.*)\)")
_MASK_ENTRY = re.compile(r"(?:\[[0-9]+\]=)?([a-z0-9][a-z0-9+.-]*(?::[a-z0-9][a-z0-9+.-]*)?)")


def list_masks(metadata_dir: Path) -> tuple[tuple[str, str], ...]:
    """Return pairs of package masks and owners from persisted metadata."""
    masks = []
    for owner in list_metadata_names(metadata_dir):
        entry = metadata_dir / owner
        if entry.is_symlink() or not entry.is_file():
            continue
        try:
            lines = entry.read_text(encoding="utf-8", errors="surrogateescape").split("\n")
        except FileNotFoundError:
            continue
        for line in lines:
            array = _MASK_ARRAY.fullmatch(line)
            if array is None:
                continue
            try:
                values = shlex.split(array[1])
            except ValueError:
                continue
            for value in values:
                mask = _MASK_ENTRY.fullmatch(value)
                if mask is not None:
                    masks.append((mask[1], owner))
    return tuple(masks)

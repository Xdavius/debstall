# SPDX-License-Identifier: GPL-3.0-or-later
"""Prepare Debstall operations without modifying system state."""

from collections import defaultdict
from collections.abc import Iterable
from dataclasses import dataclass
from functools import cmp_to_key
from hashlib import sha256
from pathlib import Path
from platform import freedesktop_os_release
from posixpath import normpath
import re
import shlex
import subprocess
from urllib.parse import unquote, urlsplit

from . import InstalledPackage, list_installed
from .apt_backend import preview_apt


@dataclass(frozen=True)
class TransactionPlan:
    arguments: tuple[str, ...]
    preview: str
    unexpected_removal: str | None = None
    status: int = 0
    allowed_removals: tuple[str, ...] | None = None
    local_artifacts: tuple[tuple[Path, str], ...] = ()


@dataclass(frozen=True)
class RemovalSelection:
    packages: tuple[InstalledPackage, ...]
    group: bool


@dataclass(frozen=True)
class RepositoryPackage:
    name: str
    version: str
    architecture: str
    origin: str
    label: str = ""

    def __post_init__(self) -> None:
        if not (
            re.fullmatch(r"[a-z0-9][a-z0-9+.-]*", self.name)
            and re.fullmatch(r"[0-9][a-zA-Z0-9:.+~_-]*", self.version)
            and re.fullmatch(r"[a-z0-9][a-z0-9-]*", self.architecture)
        ):
            raise ValueError(f"Invalid candidate metadata for {self.name}.")

    @property
    def target(self) -> str:
        spec = self.name if self.architecture == "all" else f"{self.name}:{self.architecture}"
        return f"{spec}={self.version}"


@dataclass(frozen=True)
class InstallPlan:
    recipe: Path
    name: str
    digest: str
    origin: str | None
    suite: str
    clean_build: bool
    build_only: bool
    architectures: tuple[str, ...]
    optional_architectures: tuple[str, ...]


def select_removal(metadata_dir: Path, requested: str) -> RemovalSelection:
    packages = []
    is_group = False
    for group in list_installed(metadata_dir):
        for package in group.packages:
            if group.name == requested or package.metadata_name == requested:
                packages.append(package)
                is_group |= group.name == requested and group.name != package.metadata_name
    if not packages:
        raise LookupError(requested)
    return RemovalSelection(tuple(packages), is_group)


def distribution_versions(specs: Iterable[str]) -> tuple[str, ...]:
    import apt
    import apt_pkg

    release = freedesktop_os_release()
    distro = release.get("ID")
    codename = release.get("VERSION_CODENAME")
    if distro not in ("debian", "ubuntu") or not codename:
        raise ValueError("Distribution version restore currently supports Debian and Ubuntu.")
    origins = {"Debian", "Debian-Security"} if distro == "debian" else {"Ubuntu"}
    codenames = {codename, f"{codename}-updates", f"{codename}-security"}
    cache = apt.Cache()
    versions: dict[str, list[tuple[str, set[str]]]] = defaultdict(list)
    for spec in specs:
        if spec not in cache:
            raise ValueError(f"No APT entry for {spec}.")
        available = {
            version.version
            for version in cache[spec].versions
            if version.downloadable and any(
                origin.trusted and origin.origin in origins and origin.codename in codenames
                and (distro != "ubuntu" or origin.archive in codenames)
                for origin in version.origins
            )
        }
        if not available:
            raise ValueError(f"No version from {distro} {codename} is available for {spec}.")
        versions[spec.split(":", 1)[0]].append((spec, available))

    targets: list[str] = []
    for name, variants in versions.items():
        common = set.intersection(*(available for _, available in variants))
        if not common:
            raise ValueError(f"No common distribution version for the installed architectures of {name}.")
        version = max(common, key=cmp_to_key(apt_pkg.version_compare))
        targets.extend(f"{spec}={version}" for spec, _ in variants)
    return tuple(targets)


def simulate_transaction(
    arguments: tuple[str, ...], *, allowed_removals: tuple[str, ...] | None = None,
) -> TransactionPlan:
    """Run APT simulation and flag removal of packages outside the plan."""
    if "--no-remove" in arguments:
        allowed_removals = ()
    try:
        preview, status = preview_apt(arguments), 0
    except (ValueError, SystemError) as error:
        preview, status = f"{error}\n", 1
    if status or allowed_removals is None:
        return TransactionPlan(arguments, preview, status=status, allowed_removals=allowed_removals)
    removed_packages = []
    for line in preview.splitlines():
        fields = line.split()
        if len(fields) >= 2 and fields[0] in ("Remv", "Purg"):
            removed_packages.append(fields[1])
    if not removed_packages:
        return TransactionPlan(arguments, preview, allowed_removals=allowed_removals)
    native = (
        subprocess.check_output(["dpkg", "--print-architecture"], text=True).strip()
        if allowed_removals else ""
    )
    for removed in removed_packages:
        if removed not in allowed_removals and f"{removed}:{native}" not in allowed_removals:
            return TransactionPlan(arguments, preview, removed, 1, allowed_removals)
    return TransactionPlan(arguments, preview, allowed_removals=allowed_removals)


def plan_remove(
    metadata_dir: Path, requested: str, *, restore: bool = False,
) -> TransactionPlan:
    return plan_removal_selection(select_removal(metadata_dir, requested), restore=restore)


def plan_removal_selection(selection: RemovalSelection, *, restore: bool = False) -> TransactionPlan:
    specs = tuple(dict.fromkeys(package.spec for package in selection.packages))
    if restore:
        targets = distribution_versions(specs)
        return simulate_transaction(("--allow-downgrades", "--no-remove", "install", *targets),
                                    allowed_removals=())
    return simulate_transaction(("remove", *specs), allowed_removals=specs if selection.group else None)


def repository_candidates(origin: str, names: Iterable[str]) -> tuple[RepositoryPackage, ...]:
    import apt
    import apt_pkg

    source = urlsplit(origin)
    prefix = normpath(unquote(source.path or "/")).rstrip("/") + "/"

    def from_source(uri: str) -> bool:
        candidate = urlsplit(uri)
        return (candidate.scheme == source.scheme and candidate.netloc == source.netloc
                and normpath(unquote(candidate.path)).startswith(prefix))

    cache = apt.Cache()
    native_arch = apt_pkg.config.find("APT::Architecture")
    matches = []
    for name in names:
        if name not in cache:
            continue
        package = cache[name]
        candidates = [
            version for version in package.versions
            if version.policy_priority > 0 and version.architecture in (native_arch, "all")
            and (not package.installed or apt_pkg.version_compare(version.version, package.installed.version) >= 0)
            and version.uris and all(from_source(uri) for uri in version.uris)
            and any(entry.trusted and entry.site == (source.hostname or "") for entry in version.origins)
        ]
        if candidates:
            version = max(candidates, key=lambda version: version.policy_priority)
            matches.append(RepositoryPackage(name, version.version, version.architecture, origin))
    return tuple(matches)


def plan_repository_install(
    candidates: Iterable[RepositoryPackage], selected: Iterable[str], *,
    metadata_dir: Path, recipe: str, origin: str,
) -> TransactionPlan:
    by_name = {item.name: item for item in candidates if item.origin == origin}
    targets: list[str] = []
    for name in dict.fromkeys(selected):
        if name not in by_name:
            raise LookupError(name)
        entry = metadata_dir / name
        if entry.is_symlink() or (
            entry.exists() and f'_pkgbase="{recipe}"' not in entry.read_text().splitlines()
        ):
            raise ValueError(f"{name} is already tracked by another Debstall recipe.")
        targets.append(by_name[name].target)
    if not targets:
        raise ValueError("Select at least one package.")
    return simulate_transaction(("--no-remove", "--reinstall", "install", *targets), allowed_removals=())


def plan_install(
    recipe: Path, name: str, *, native: str, suite: str, build_only: bool,
    foreign: Iterable[str] = (), requested: Iterable[str] = (),
    origin: str | None = None, inside_clean_build: bool = False,
) -> InstallPlan:
    """Prepare build routing and architecture choices before artifacts exist."""
    data = recipe.read_bytes()
    text = data.decode("utf-8", errors="replace")
    clean = not inside_clean_build and not re.search(
        r"""^[ \t]*clean_build=(?:false|"false"|'false')[ \t]*(?:#.*)?$""", text, re.M,
    )
    optional: tuple[str, ...] = ()
    declared = re.search(r"^[ \t]*arch=\(([^()]*)\)[ \t]*(?:#.*)?$", text, re.M)
    try:
        arches = set(shlex.split(declared[1], comments=True)) if declared else set()
    except ValueError:
        arches = set()
    # Dynamic Bash declarations remain the build runner's responsibility.
    static_arches = bool(arches) and all(re.fullmatch(r"[a-z0-9_]+", arch) for arch in arches)
    can_build_i386 = not static_arches or bool(arches & {"i386", "i686", "all", "any"})
    if clean and native == "amd64" and can_build_i386 and (build_only or "i386" in foreign) and not re.search(
        r"""^[ \t]*multiarch=(?:false|"false"|'false')[ \t]*(?:#.*)?$""", text, re.M,
    ):
        optional = ("i386",)
    choices = tuple(dict.fromkeys(requested))
    if any(arch not in optional for arch in choices):
        raise ValueError("Requested architecture is unavailable for this recipe.")
    return InstallPlan(recipe, name, sha256(data).hexdigest(), origin, suite, clean,
                       build_only, (native, *choices), optional)

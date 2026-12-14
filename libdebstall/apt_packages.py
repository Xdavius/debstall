# SPDX-License-Identifier: GPL-3.0-or-later
"""APT package selection for the shared frontend."""

from collections.abc import Iterable
from dataclasses import dataclass
from pathlib import Path
import re

from . import list_installed, list_masks, search
from .catalog import RecipeMatch
from .planning import TransactionPlan, simulate_transaction

_NAME = re.compile(r"[a-z0-9][a-z0-9+.-]+")
_SPEC = re.compile(r"[a-z0-9][a-z0-9+.-]+(?::[a-z0-9][a-z0-9-]*)?")
_UPGRADE = re.compile(r"^Inst (\S+) \[[^]]+\] \((\S+)", re.M)
_INSTALL = re.compile(r"^Inst (\S+)", re.M)


@dataclass(frozen=True)
class AptCandidate:
    name: str
    version: str
    origin: str


@dataclass(frozen=True)
class InstallProviders:
    apt: AptCandidate | None
    recipes: tuple[RecipeMatch, ...]


def _package(spec: str):
    import apt

    if not _SPEC.fullmatch(spec):
        raise ValueError(f"Invalid APT package name: {spec}")
    cache = apt.Cache()
    if spec not in cache:
        raise LookupError(spec)
    return cache[spec]


def apt_candidate(spec: str) -> AptCandidate | None:
    try:
        candidate = _package(spec).candidate
    except LookupError:
        return None
    if candidate is None or not candidate.downloadable:
        return None
    origins = tuple(dict.fromkeys(
        entry.origin or entry.site or entry.archive for entry in candidate.origins if entry.trusted
    ))
    if not origins:
        return None
    return AptCandidate(spec, candidate.version, ", ".join(filter(None, origins)))


def install_providers(name: str, catalogs: Iterable[str], metadata: Path) -> InstallProviders:
    if not _NAME.fullmatch(name):
        raise ValueError(f"Invalid package name: {name}")
    literal = name.replace(".", "[.]").replace("+", "[+]")
    recipes = search(
        catalogs, f"^{literal}(:pkgbase)?$", masked={mask for mask, _ in list_masks(metadata)},
    )
    return InstallProviders(apt_candidate(name), recipes.matches)


def search_apt(pattern: str, *, by_description: bool = False) -> tuple[str, ...]:
    import apt

    try:
        query = re.compile(pattern, re.IGNORECASE)
    except re.error as error:
        raise ValueError(f"Invalid APT search expression: {error}") from error
    matches = set()
    with apt.Cache() as cache:
        for package in cache:
            candidate = package.candidate
            if candidate is None:
                continue
            if query.search(package.name) or (by_description and query.search(candidate.description)):
                matches.add(f"{package.name} - {candidate.summary}")
    return tuple(sorted(matches))


def _plan_upgrade(metadata: Path | None) -> TransactionPlan:
    preview = simulate_transaction(("--no-remove", "upgrade"), allowed_removals=())
    upgrades = _UPGRADE.findall(preview.preview)
    if preview.status or metadata is None or not upgrades:
        return preview
    recipes = {
        package.name for group in list_installed(metadata) for package in group.packages
        if not group.name.endswith("-repo") or package.metadata_name == group.name
    }
    if not any(spec.split(":", 1)[0] in recipes for spec, _ in upgrades):
        return preview
    targets = tuple(f"{spec}={version}" for spec, version in upgrades if spec.split(":", 1)[0] not in recipes)
    if not targets:
        return TransactionPlan((), "")
    plan = simulate_transaction(("--no-remove", "install", *targets), allowed_removals=())
    for spec in _INSTALL.findall(plan.preview):
        if spec.split(":", 1)[0] in recipes:
            raise ValueError(f"The APT upgrade would replace a Debstall recipe package: {spec}")
    return plan


def plan_apt(operation: str, package: str = "", *, metadata: Path | None = None) -> TransactionPlan:
    if operation == "upgrade" and not package:
        return _plan_upgrade(metadata)
    if operation == "install":
        candidate = apt_candidate(package)
        if candidate is None:
            raise LookupError(package)
        return simulate_transaction(("--no-remove", "install", f"{candidate.name}={candidate.version}"), allowed_removals=())
    if operation == "remove" and _package(package).is_installed:
        return simulate_transaction(("remove", package))
    if operation == "remove":
        raise LookupError(package)
    raise ValueError(f"Invalid APT operation: {operation}")

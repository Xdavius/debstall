# SPDX-License-Identifier: GPL-3.0-or-later
"""Prepare and apply operations that also change Debstall's tracking state."""

from collections.abc import Callable, Iterable
from dataclasses import dataclass, replace
import os
from pathlib import Path
import re
import subprocess

from .execution import TransactionEvent, TransactionResult, execute_transaction
from .planning import (
    RepositoryPackage, TransactionPlan, plan_removal_selection, plan_repository_install,
    repository_candidates, select_removal,
)
from .state import record_group, remove_records

_NAME = re.compile(r"[a-z0-9][a-z0-9+.-]+")
_ORIGIN = re.compile(r"(?:https?://[a-zA-Z0-9.:-]+|file:)/[a-zA-Z0-9_./%+~@-]*")


@dataclass(frozen=True)
class PreparedTransaction:
    plan: TransactionPlan
    requested: str
    packages: tuple[str, ...]
    metadata_names: tuple[str, ...] = ()
    restored: tuple[str, ...] = ()
    origin: str = ""
    targets: tuple[str, ...] = ()


class TrackingError(RuntimeError):
    """APT succeeded and writing its tracking state failed."""


def prepare_removal(metadata: Path, requested: str, *, restore: bool = False) -> PreparedTransaction:
    selection = select_removal(metadata, requested)
    plan = plan_removal_selection(selection, restore=restore)
    return PreparedTransaction(
        plan, requested, tuple(dict.fromkeys(package.spec for package in selection.packages)),
        metadata_names=tuple(dict.fromkeys(package.metadata_name for package in selection.packages)),
        restored=plan.arguments[3:] if restore else (),
    )


def list_repository_packages(
    manifests: Path, recipe: str, names: Iterable[str] = (),
) -> tuple[str, tuple[RepositoryPackage, ...]]:
    if not _NAME.fullmatch(recipe) or not recipe.endswith("-repo"):
        raise ValueError("Expected the name of an installed -repo recipe.")
    manifest = manifests / f"{recipe}.list"
    status = subprocess.run(
        ["dpkg-query", "-W", "-f=${db:Status-Status}", "--", recipe],
        capture_output=True, text=True,
    )
    if status.stdout != "installed" or not manifest.is_file():
        raise LookupError(recipe)
    lines = manifest.read_text(encoding="utf-8").splitlines()
    if not lines or not _ORIGIN.fullmatch(lines[0]):
        raise ValueError(f"Invalid APT origin for {recipe}.")
    origin = lines[0]
    labels: dict[str, str] = {}
    for line in lines[1:]:
        name, _, label = line.partition("\t")
        if not name or name.startswith("#"):
            continue
        if not _NAME.fullmatch(name) or name == recipe or name in labels:
            raise ValueError(f"Invalid package in the APT manifest for {recipe}.")
        labels[name] = label
    selected = tuple(dict.fromkeys(names)) or tuple(labels)
    if any(not _NAME.fullmatch(name) or name == recipe for name in selected):
        raise ValueError("Invalid APT package selection.")
    candidates = repository_candidates(origin, selected) if selected else ()
    return origin, tuple(replace(candidate, label=labels.get(candidate.name, "")) for candidate in candidates)


def prepare_repository_selection(
    metadata: Path, manifests: Path, recipe: str, names: Iterable[str],
) -> PreparedTransaction:
    packages = tuple(dict.fromkeys(names))
    origin, candidates = list_repository_packages(manifests, recipe, packages)
    plan = plan_repository_install(candidates, packages, metadata_dir=metadata, recipe=recipe, origin=origin)
    targets = tuple(f"{item.name}:{item.architecture}={item.version}" for item in candidates)
    return PreparedTransaction(plan, recipe, packages, origin=origin, targets=targets)


def apply_prepared(
    prepared: PreparedTransaction, *, metadata: Path, manifests: Path, preferences: Path,
    confirmed: bool, progress: Callable[[TransactionEvent], None] | None = None,
) -> TransactionResult:
    if not confirmed or prepared.plan.status or prepared.plan.unexpected_removal:
        return execute_transaction(prepared.plan, confirmed=confirmed, progress=progress)
    if os.geteuid() != 0:
        raise PermissionError("Applying a tracked transaction requires an authorized root process.")
    try:
        current = (
            prepare_repository_selection(metadata, manifests, prepared.requested, prepared.packages)
            if prepared.origin else prepare_removal(metadata, prepared.requested, restore=bool(prepared.restored))
        )
    except (LookupError, ValueError):
        return TransactionResult("changed", 1)
    if (
        replace(current, plan=prepared.plan) != prepared
        or current.plan.arguments != prepared.plan.arguments
        or current.plan.allowed_removals != prepared.plan.allowed_removals
    ):
        return TransactionResult("changed", 1, current.plan)
    result = execute_transaction(prepared.plan, confirmed=confirmed, progress=progress)
    if result.disposition == "applied":
        try:
            if prepared.origin:
                record_group(metadata, "repo", prepared.requested, prepared.origin, prepared.targets)
            else:
                remove_records(metadata, prepared.metadata_names, preferences, prepared.restored)
        except (OSError, ValueError, subprocess.CalledProcessError) as error:
            raise TrackingError(str(error)) from error
    return result

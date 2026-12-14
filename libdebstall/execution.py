# SPDX-License-Identifier: GPL-3.0-or-later
"""Execute an approved, revalidated APT transaction."""

from collections.abc import Callable, Iterable
from dataclasses import dataclass, replace
from hashlib import file_digest
import json
import os
from pathlib import Path
import re
from stat import S_ISREG
import subprocess
from typing import Literal

from .apt_backend import STALE
from .planning import TransactionPlan, simulate_transaction


Phase = Literal["revalidate", "apply", "output", "complete", "failed"]
Disposition = Literal["declined", "blocked", "changed", "failed", "applied"]
_ACTION = re.compile(r"^(Inst|Conf|Remv|Purg)\s")
_TARGET = re.compile(r"[a-z0-9][a-z0-9+.-]*(?::[a-z0-9][a-z0-9-]*)?(?:=[0-9][a-zA-Z0-9:.+~_-]*)?")
_OPTIONS = {"--no-remove", "--reinstall", "--allow-downgrades", "--allow-remove-essential"}


@dataclass(frozen=True)
class TransactionEvent:
    phase: Phase
    detail: str = ""


@dataclass(frozen=True)
class TransactionResult:
    disposition: Disposition
    status: int
    current_plan: TransactionPlan | None = None


def _actions(preview: str) -> tuple[str, ...]:
    return tuple(" ".join(line.split()) for line in preview.splitlines() if _ACTION.match(line))


def _validate_arguments(arguments: tuple[str, ...], local_paths: frozenset[str]) -> None:
    operands = list(arguments)
    options = set()
    while operands and operands[0] in _OPTIONS:
        options.add(operands.pop(0))
    if operands == ["upgrade"] and arguments == ("--no-remove", "upgrade") and not local_paths:
        return
    if len(operands) < 2 or operands[0] not in ("install", "remove", "purge"):
        raise ValueError("Invalid APT transaction.")
    if not all(_TARGET.fullmatch(target) or target in local_paths for target in operands[1:]):
        raise ValueError("Invalid APT transaction target.")
    if operands[0] in ("remove", "purge") and (
        options - {"--allow-remove-essential"} or local_paths or any("=" in target for target in operands[1:])
    ):
        raise ValueError("Invalid APT removal options.")
    if "--allow-downgrades" in options and (
        "--no-remove" not in options and not all(target in local_paths for target in operands[1:]) or any(
            "=" not in target and target not in local_paths for target in operands[1:]
        )
    ):
        raise ValueError("A downgrade requires explicit versions and protection against removals.")


def _artifact_digest(path: Path) -> str:
    if not path.is_absolute() or path.suffix != ".deb":
        raise ValueError(f"Invalid local package artifact: {path}")
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as artifact:
        if not S_ISREG(os.fstat(artifact.fileno()).st_mode):
            raise ValueError(f"Invalid local package artifact: {path}")
        return file_digest(artifact, "sha256").hexdigest()


def plan_local_install(artifacts: Iterable[Path], *, legacy_repo_migration: bool = False) -> TransactionPlan:
    """Prepare a no-removal installation of the validated clean-build artifacts."""
    paths = tuple(dict.fromkeys(artifacts))
    if not paths or (legacy_repo_migration and len(paths) != 1):
        raise ValueError("Invalid artifact group for local installation.")
    options: tuple[str, ...] = ("--no-remove", "--reinstall")
    if legacy_repo_migration:
        options += ("--allow-downgrades",)
    return plan_artifact_install(paths, options, allowed_removals=())


def plan_artifact_install(
    paths: tuple[Path, ...], options: tuple[str, ...], *, allowed_removals: tuple[str, ...] | None,
) -> TransactionPlan:
    files = tuple((path, _artifact_digest(path)) for path in paths)
    plan = simulate_transaction((*options, "install", *(str(path) for path in paths)), allowed_removals=allowed_removals)
    return replace(plan, local_artifacts=files)


def _artifacts_unchanged(plan: TransactionPlan) -> bool:
    try:
        return all(_artifact_digest(path) == digest for path, digest in plan.local_artifacts)
    except (OSError, ValueError):
        return False


def _apply_bindings(plan: TransactionPlan, interactive: bool, output: Callable[[str], None]) -> int:
    command = ["/usr/bin/python3", "-IB", str(Path(__file__).with_name("apt_backend.py"))]
    if os.geteuid() != 0:
        command = (["sudo"] if interactive else ["sudo", "-n"]) + command
    with subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, text=True, errors="replace",
        env={**os.environ, "DEBIAN_FRONTEND": "noninteractive"},
    ) as process:
        assert process.stdin is not None and process.stdout is not None
        try:
            json.dump({
                "arguments": plan.arguments, "preview": plan.preview,
                "artifacts": {str(path): digest for path, digest in plan.local_artifacts},
            }, process.stdin)
            process.stdin.close()
        except BrokenPipeError:
            pass
        for line in process.stdout:
            output(line)
        return process.wait()


def execute_transaction(
    plan: TransactionPlan, *, confirmed: bool, interactive: bool = False,
    progress: Callable[[TransactionEvent], None] | None = None,
) -> TransactionResult:
    """Apply a confirmed package transaction and report its execution status."""
    def emit(phase: Phase, detail: str = "") -> None:
        if progress is not None:
            progress(TransactionEvent(phase, detail))

    if not confirmed:
        return TransactionResult("declined", 0)
    if plan.status or plan.unexpected_removal:
        return TransactionResult("blocked", plan.status or 1, plan)
    if not plan.arguments:
        return TransactionResult("applied", 0)

    _validate_arguments(plan.arguments, frozenset(str(path) for path, _ in plan.local_artifacts))
    emit("revalidate")
    if not _artifacts_unchanged(plan):
        emit("failed", "artifact_changed")
        return TransactionResult("changed", 1)
    current = simulate_transaction(plan.arguments, allowed_removals=plan.allowed_removals)
    if current.status or current.unexpected_removal:
        emit("failed", "simulation_refused")
        return TransactionResult("blocked", current.status or 1, current)
    if _actions(current.preview) != _actions(plan.preview):
        emit("failed", "transaction_changed")
        return TransactionResult("changed", 1, current)

    if not _artifacts_unchanged(plan):
        emit("failed", "artifact_changed")
        return TransactionResult("changed", 1)

    emit("apply")
    status = _apply_bindings(plan, interactive, lambda line: emit("output", line))
    if status == STALE:
        emit("failed", "transaction_changed")
        return TransactionResult("changed", 1)
    if status:
        emit("failed", "apt_failed")
        return TransactionResult("failed", status)
    emit("complete")
    return TransactionResult("applied", 0)


_INSTALLED_TARGET = re.compile(
    r"(?P<name>[a-z0-9][a-z0-9+.-]*):(?P<arch>[a-z0-9][a-z0-9-]*)="
    r"(?P<version>[0-9][a-zA-Z0-9:.+~_-]*)"
)
_INSTALLED_FORMAT = r"${Package}\t${Architecture}\t${Version}\t${db:Status-Status}\n"


def unverified_installations(targets: Iterable[str]) -> tuple[str, ...]:
    """Return exact name, architecture and version targets dpkg cannot confirm."""
    expected = {}
    for target in targets:
        match = _INSTALLED_TARGET.fullmatch(target)
        if not match:
            raise ValueError(f"Invalid installed package target: {target}")
        name, arch, version = match.groups()
        query = name if arch == "all" else f"{name}:{arch}"
        expected[target] = query, f"{name}\t{arch}\t{version}\tinstalled"
    if not expected:
        return ()
    queries = tuple(dict.fromkeys(query for query, _ in expected.values()))
    status = subprocess.run(
        ["dpkg-query", "-W", f"-f={_INSTALLED_FORMAT}", "--", *queries],
        capture_output=True, text=True,
    )
    installed = set(status.stdout.splitlines())
    return tuple(target for target, (_, row) in expected.items() if row not in installed)

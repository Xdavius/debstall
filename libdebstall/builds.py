# SPDX-License-Identifier: GPL-3.0-or-later
"""Run the existing clean-build worker with a validated Debstall build plan."""

from collections.abc import Callable
from dataclasses import dataclass
from hashlib import sha256
from pathlib import Path
import re
import subprocess
from typing import Literal

from .planning import InstallPlan


@dataclass(frozen=True)
class BuildEvent:
    phase: Literal["start", "output", "complete", "failed"]
    architecture: str
    detail: str = ""


@dataclass(frozen=True)
class BuildResult:
    artifacts: tuple[Path, ...]
    status: int = 0


def build_recipe(
    plan: InstallPlan, *, runner: Path, workspace: Path,
    worker: str | None = None, progress: Callable[[BuildEvent], None] | None = None,
) -> BuildResult:
    """Build the selected architectures with the clean-build worker."""
    if not plan.clean_build or not plan.architectures:
        raise ValueError("A clean build plan is required.")
    if any(arch not in ("amd64", "i386") for arch in plan.architectures):
        raise ValueError("Unsupported clean-build architecture.")
    if sha256(plan.recipe.read_bytes()).hexdigest() != plan.digest:
        raise ValueError("Recipe changed during preparation. Retry the operation.")

    workspace.mkdir(parents=True, exist_ok=True)
    artifacts: dict[str, Path] = {}
    for arch in plan.architectures:
        destination = workspace / arch
        destination.mkdir(exist_ok=True)
        if destination.is_symlink() or not destination.is_dir():
            raise ValueError(f"Invalid build directory: {destination}")
        command = ["bash", str(runner), "--arch", arch, "--output", str(destination)]
        if plan.suite:
            command.extend(("--suite", plan.suite.rpartition(":")[2]))
        command.append(str(plan.recipe))
        if worker:
            command = ["runuser", "-u", worker, "--", *command]
        if progress is not None:
            progress(BuildEvent("start", arch))
        with subprocess.Popen(
            command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, text=True, errors="replace",
        ) as process:
            assert process.stdout is not None
            for line in process.stdout:
                if progress is not None:
                    progress(BuildEvent("output", arch, line))
            status = process.wait()
        if status:
            if progress is not None:
                progress(BuildEvent("failed", arch, f"exit status {status}"))
            return BuildResult((), status)

        if sha256(plan.recipe.read_bytes()).hexdigest() != plan.digest:
            if progress is not None:
                progress(BuildEvent("failed", arch, "recipe changed during the build"))
            return BuildResult((), 1)
        packages = sorted(destination.glob("*.deb"))
        if not packages or any(
            path.is_symlink() or not path.is_file() or not re.fullmatch(r"[a-zA-Z0-9._+~:-]+\.deb", path.name)
            for path in packages
        ):
            if progress is not None:
                progress(BuildEvent("failed", arch, "missing or invalid build artifacts"))
            return BuildResult((), 1)
        for package in packages:
            artifacts.setdefault(package.name, package)
        if progress is not None:
            progress(BuildEvent("complete", arch))
    return BuildResult(tuple(artifacts.values()))

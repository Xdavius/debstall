# SPDX-License-Identifier: GPL-3.0-or-later
"""Detect recipe updates without compiling or modifying APT."""

from collections.abc import Iterable
from dataclasses import dataclass
from pathlib import Path
import re
import subprocess

from . import list_installed
from .catalog import CatalogFailure, _fetch, _fields


@dataclass(frozen=True)
class HostTarget:
    architecture: str
    architecture_alias: str
    release: str
    release_number: str = ""
    base_release: str = ""
    base_number: str = ""


@dataclass(frozen=True)
class UpdateCandidate:
    recipe: str
    package: str
    installed_version: str
    version: str
    catalog: str
    architectures: tuple[str, ...]
    repository: bool


@dataclass(frozen=True)
class UpdateIssue:
    recipe: str
    catalog: str
    reason: str


@dataclass(frozen=True)
class UpgradePlan:
    repositories: tuple[UpdateCandidate, ...]
    recipes: tuple[UpdateCandidate, ...]
    issues: tuple[UpdateIssue, ...]


@dataclass(frozen=True)
class CatalogVersion:
    version: str
    source_package: str | None = None


def _compare(first: str, op: str, second: str) -> bool:
    result = subprocess.run(["dpkg", "--compare-versions", first, op, second])
    if result.returncode not in (0, 1):
        result.check_returncode()
    return result.returncode == 0


def _matches_release(pattern: str, host: HostTarget) -> bool:
    distro, _, version = pattern.lower().partition("[")[0].partition(":")
    for release, number in ((host.release, host.release_number), (host.base_release, host.base_number)):
        name, _, codename = release.lower().partition(":")
        if name and (distro == "*" or distro == name):
            if version == "*" or (version and version in (codename, number)):
                return True
    return False


def _git_revision(source: str) -> str:
    locator = source.partition("::")[2] if "::" in source else source
    url, _, selector = locator.removeprefix("git+").partition("#")
    key, _, value = selector.partition("=")
    if key == "commit" and value:
        revision = value
    else:
        ref = value if key in ("tag", "branch") and value else "HEAD"
        result = subprocess.run(
            ["git", "ls-remote", "--", url, ref],
            capture_output=True, text=True, check=True,
        )
        revision = result.stdout.split(maxsplit=1)[0] if result.stdout else ""
    if not re.fullmatch(r"[a-fA-F0-9]{8,64}", revision):
        raise ValueError("Git revision is unavailable")
    return revision[:8]


def _candidate(catalog: str, recipe: str, host: HostTarget, architectures: set[str]) -> CatalogVersion | UpdateIssue:
    index = _fetch(catalog, f"packages/{recipe}/.SRCINFO")
    if isinstance(index, CatalogFailure):
        return UpdateIssue(recipe, catalog, "catalog_unavailable")
    fields: dict[str, list[str]] = {}
    for key, value in _fields(index.splitlines()):
        if key == "pkgname":
            break
        fields.setdefault(key, []).append(value)
    if fields.get("pkgbase", [""])[0] != recipe or not fields.get("pkgver"):
        return UpdateIssue(recipe, catalog, "invalid_metadata")
    supported = set(fields.get("arch", []))
    if supported and not supported.intersection(("all", "any")):
        required = architectures or {host.architecture}
        aliases = {"amd64": "x86_64", "i386": "i686", "arm64": "aarch64", "armhf": "armv7h", "armel": "arm"}
        if host.architecture_alias:
            aliases[host.architecture] = host.architecture_alias
        if any(arch not in supported and aliases.get(arch) not in supported for arch in required):
            return UpdateIssue(recipe, catalog, "incompatible_architecture")
    if fields.get("compatible") and not any(_matches_release(p, host) for p in fields["compatible"]):
        return UpdateIssue(recipe, catalog, "incompatible_release")
    if any(_matches_release(p, host) for p in fields.get("incompatible", [])):
        return UpdateIssue(recipe, catalog, "incompatible_release")

    if "debian_version" in fields:
        version = fields["debian_version"][0]
        source = fields.get("debian_source_package", [recipe])[0]
        if (len(fields["debian_version"]) != 1 or len(fields.get("debian_source_package", [source])) != 1
                or not re.fullmatch(r"[0-9][a-zA-Z0-9:.+~_-]*", version)
                or not re.fullmatch(r"[a-z0-9][a-z0-9.+-]+", source)):
            return UpdateIssue(recipe, catalog, "invalid_metadata")
        return CatalogVersion(version, source)

    epoch = fields.get("epoch", [""])[0]
    pkgver = fields["pkgver"][0]
    pkgrel = fields.get("pkgrel", ["1"])[0]
    suffix = "debstall" if recipe.endswith("-repo") else "pacstall"
    version = f"{epoch + ':' if epoch else ''}{pkgver}-{suffix}{pkgrel}"
    if recipe.endswith("-git"):
        try:
            version += f"~git{_git_revision(fields.get('source', [''])[0])}"
        except (ValueError, subprocess.CalledProcessError):
            return UpdateIssue(recipe, catalog, "git_revision_unavailable")
    if not re.fullmatch(r"[0-9][a-zA-Z0-9:.+~_-]*", version):
        return UpdateIssue(recipe, catalog, "invalid_metadata")
    return CatalogVersion(version)


def _origin_url(origin: str, branch: str) -> str:
    origin = origin.rstrip("/")
    if not branch:
        return origin
    if origin.startswith("https://github.com/"):
        return origin.replace("https://github.com/", "https://raw.githubusercontent.com/", 1) + "/" + branch
    for host, marker in (("gitlab.com", "/-/raw/"), ("git.sr.ht", "/blob/"), ("codeberg.org", "/raw/branch/")):
        if f"://{host}/" in origin and marker not in origin:
            return origin + marker + branch
    return origin


def _is_upgrade(installed: str, candidate: str, repository: bool) -> bool:
    if repository and re.search(r"-pacstall[0-9]+$", installed):
        normalized = re.sub(r"-pacstall([0-9]+)$", r"-debstall\1", installed)
        return _compare(normalized, "le", candidate)
    if "~git" in installed and "~git" in candidate and installed.rsplit("~git", 1)[1] != candidate.rsplit("~git", 1)[1]:
        return True
    return _compare(installed, "lt", candidate)


def candidate_is_current(
    catalog: str, recipe: str, version: str, host: HostTarget, architectures: Iterable[str],
) -> bool:
    """Check that the approved candidate still exists for the required targets."""
    candidate = _candidate(catalog, recipe, host, set(architectures))
    return isinstance(candidate, CatalogVersion) and candidate.version == version


def plan_upgrade(
    metadata_dir: Path, catalogs: Iterable[str], host: HostTarget, *,
    phase: str = "all",
) -> UpgradePlan:
    """Find recipe candidates for repository and regular upgrade phases."""
    catalogs = tuple(dict.fromkeys(catalog.rstrip("/") for catalog in catalogs))
    repositories: list[UpdateCandidate] = []
    recipes: list[UpdateCandidate] = []
    issues: list[UpdateIssue] = []
    cache: dict[tuple[str, str], CatalogVersion | UpdateIssue] = {}
    metadata_cache: dict[str, dict[str, str]] = {}
    for group in list_installed(metadata_dir):
        repository = group.name.endswith("-repo")
        if (phase == "repositories" and not repository) or (phase == "recipes" and repository):
            continue
        required = {
            member.architecture for member in group.packages
            if member.architecture != "all" and not (
                repository and member.metadata_name != group.name
            )
        }
        for installed in group.packages:
            name = installed.metadata_name
            if name not in metadata_cache:
                try:
                    metadata_lines = (metadata_dir / name).read_text().splitlines()
                except FileNotFoundError:
                    issues.append(UpdateIssue(group.name, "", "installed_metadata_missing"))
                    continue
                metadata_cache[name] = {
                    key: value.strip('"') for key, value in _fields(metadata_lines)
                }
            metadata = metadata_cache[name]
            if metadata.get("_upgrade") == "false" or "_apt_repo_uri" in metadata:
                continue
            native_source = (metadata.get("_debian_source_group") == "true" and not repository
                             and not re.search(r"-pacstall[0-9]+(?:~git[a-fA-F0-9]+)?$", installed.version))
            source_package = None
            if native_source:
                source = subprocess.run(
                    ["dpkg-query", "-W", "-f=${source:Package}", "--", installed.spec],
                    capture_output=True, text=True,
                )
                if source.returncode == 0:
                    source_package = source.stdout.strip()
            origin = _origin_url(metadata.get("_remoterepo", ""), metadata.get("_remotebranch", ""))
            options = (origin,) if repository and origin in catalogs else catalogs
            best = None
            preferred = None
            for catalog in options:
                key = group.name, catalog
                if key not in cache:
                    cache[key] = _candidate(catalog, group.name, host, required)
                candidate_version = cache[key]
                if isinstance(candidate_version, UpdateIssue):
                    if candidate_version not in issues:
                        issues.append(candidate_version)
                    continue
                if native_source and candidate_version.source_package is None:
                    issue = UpdateIssue(group.name, catalog, "debian_source_version_unknown")
                    if issue not in issues:
                        issues.append(issue)
                    continue
                if candidate_version.source_package is not None and candidate_version.source_package != source_package:
                    continue
                version = candidate_version.version
                if catalog == origin:
                    preferred = version
                if best is None or _compare(best[0], "lt", version):
                    best = version, catalog
            if not options:
                issue = UpdateIssue(group.name, "", "no_configured_catalog")
                if issue not in issues:
                    issues.append(issue)
            if preferred == installed.version:
                continue
            if best is not None and _is_upgrade(installed.version, best[0], repository):
                candidate = UpdateCandidate(
                    group.name, name, installed.version, best[0], best[1],
                    tuple(sorted(required)), repository,
                )
                destination = repositories if repository else recipes
                if candidate not in destination:
                    destination.append(candidate)
    return UpgradePlan(tuple(repositories), tuple(recipes), tuple(issues))

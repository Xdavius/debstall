# SPDX-License-Identifier: GPL-3.0-or-later
"""Read-only search of Debstall recipe catalogs."""

from collections.abc import Collection, Iterable, Iterator
from dataclasses import dataclass
from itertools import chain
import os
import re
import subprocess


_IDENTIFIER = re.compile(r"[a-z0-9][a-z0-9+.-]*(?::[a-z0-9][a-z0-9+.-]*)?")


@dataclass(frozen=True)
class RecipeMatch:
    identifier: str
    catalog: str
    description: str | None = None


@dataclass(frozen=True)
class CatalogFailure:
    catalog: str
    detail: str


@dataclass(frozen=True)
class SearchResult:
    matches: tuple[RecipeMatch, ...]
    failures: tuple[CatalogFailure, ...]


@dataclass(frozen=True)
class RecipeDetails:
    identifier: str
    catalog: str
    lines: tuple[str, ...]

    @property
    def fields(self) -> tuple[tuple[str, str], ...]:
        """Return ordered fields, including repeated dependencies and sources."""
        return tuple(_fields(self.lines))


def _fetch(catalog: str, index: str) -> str | CatalogFailure:
    fetched = subprocess.run(
        ["curl", "-fsSL", "--", f"{catalog.rstrip('/')}/{index}"],
        capture_output=True,
        encoding="utf-8",
        errors="replace",
    )
    if fetched.returncode:
        return CatalogFailure(catalog, fetched.stderr.strip())
    return fetched.stdout


def _fields(lines: Iterable[str]) -> Iterator[tuple[str, str]]:
    for line in lines:
        key, separator, value = line.partition("=")
        if separator:
            yield key.strip(), value.strip()


def _blocks(index: str) -> Iterator[tuple[str, tuple[str, ...]]]:
    block: list[str] = []
    for line in chain(index.splitlines(), ("---",)):
        if line == "---":
            if block:
                _, _, base = block[0].partition("=")
                yield base.strip(), tuple(block)
                block = []
        elif block or line.strip().startswith("pkgbase ="):
            block.append(line)


def _members(block: tuple[str, ...]) -> Iterator[tuple[str, tuple[str, ...]]]:
    index = 0
    while index < len(block):
        line = block[index].strip()
        if not line.startswith("pkgname ="):
            index += 1
            continue
        name = line.partition("=")[2].strip()
        start = index
        index += 1
        while index < len(block):
            line = block[index].strip()
            if not line or line.startswith("pkgname ="):
                break
            index += 1
        yield name, block[start:index]


def get_recipe_details(catalog: str, identifier: str) -> RecipeDetails | CatalogFailure | None:
    """Get the catalog entry for a recipe base or a specific split member."""
    index = _fetch(catalog, "srclist")
    if isinstance(index, CatalogFailure):
        return index
    base, _, member = identifier.partition(":")
    for name, block in _blocks(index):
        if name != base:
            continue
        if not member or member == "pkgbase":
            return RecipeDetails(identifier, catalog, block)
        for child, lines in _members(block):
            if child == member:
                return RecipeDetails(identifier, catalog, lines)
    return None


def _description_matches(index: str, pattern: str, allowed: set[str]) -> Iterator[tuple[str, str]]:
    quoted = len(pattern) >= 2 and pattern[0] in ("'", '"') and pattern[-1] == pattern[0]
    term = pattern[1:-1] if quoted else pattern.lower()
    child = ""
    if not quoted and ":" in term and not any(char.isspace() for char in term):
        term, _, child = term.partition(":")

    for base, block in _blocks(index):
        members = tuple(_members(block))
        description = next((value for key, value in _fields(block) if key == "pkgdesc"), "")
        identifier = base if base in allowed else f"{base}:pkgbase"
        rows = [(identifier, base, description)]
        if child != "pkgbase":
            for name, lines in members:
                member_description = dict(_fields(lines)).get("pkgdesc") or description
                member_identifier = f"{base}:{name}"
                rows.append((member_identifier, member_identifier, member_description))

        for identifier, name, description in rows:
            if identifier not in allowed:
                continue
            if child and child != "pkgbase" and identifier != f"{term}:{child}":
                continue
            text = f"{name} - {description}"
            if term in (text if quoted else text.lower()):
                yield identifier, description


def search(
    catalogs: Iterable[str], pattern: str, *,
    masked: Collection[str] = (), by_description: bool = False,
) -> SearchResult:
    """Search normalized catalog URLs by package name or description."""
    matches: list[RecipeMatch] = []
    failures: list[CatalogFailure] = []
    for catalog in catalogs:
        package_list = _fetch(catalog, "packagelist")
        if isinstance(package_list, CatalogFailure):
            failures.append(package_list)
            continue

        if by_description:
            index = _fetch(catalog, "srclist")
            if isinstance(index, CatalogFailure):
                failures.append(index)
                continue
            allowed = set(package_list.splitlines()).difference(masked)
            matches.extend(
                RecipeMatch(identifier, catalog, description)
                for identifier, description in _description_matches(index, pattern, allowed)
                if _IDENTIFIER.fullmatch(identifier)
            )
            continue

        # Use the same regular expression dialect as the Bash client. Pass the
        # pattern as data so it cannot change the matching program.
        filtered = subprocess.run(
            ["awk", 'BEGIN { pattern = ENVIRON["DEBSTALL_SEARCH_PATTERN"] } $1 ~ pattern'],
            env={**os.environ, "DEBSTALL_SEARCH_PATTERN": pattern},
            input=package_list,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            check=True,
        )
        matches.extend(
            RecipeMatch(identifier, catalog)
            for identifier in filtered.stdout.splitlines()
            if _IDENTIFIER.fullmatch(identifier) and identifier not in masked
        )
    return SearchResult(tuple(matches), tuple(failures))

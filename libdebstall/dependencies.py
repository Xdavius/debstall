# SPDX-License-Identifier: GPL-3.0-or-later
"""Read dependency availability from the configured APT cache."""

from collections.abc import Iterable
from dataclasses import dataclass
import operator
import re
from typing import Literal


Status = Literal["installed", "available", "unsatisfied", "missing"]
_RELATION = re.compile(
    r"(?P<name>[a-z0-9][a-z0-9+.-]*)(?::(?P<arch>[a-z0-9-]+))?"
    r"(?:\s*(?P<op><<|<=|>=|>>|=|<|>)\s*(?P<version>\S+))?"
)
_COMPARE = {
    "=": operator.eq, "<": operator.lt, "<<": operator.lt, "<=": operator.le,
    ">": operator.gt, ">>": operator.gt, ">=": operator.ge,
}


@dataclass(frozen=True)
class _Relation:
    name: str
    architecture: str | None
    operator: str | None
    version: str | None


def _parse_dependency(spec: str) -> _Relation:
    relation = _RELATION.fullmatch(spec.partition(": ")[0].strip())
    if not relation:
        raise ValueError(f"Invalid APT dependency: {spec}")
    return _Relation(relation["name"], relation["arch"], relation["op"], relation["version"])


class DependencyCache:
    """Check individual dependencies without marking packages for installation."""

    def __init__(self) -> None:
        import apt
        import apt_pkg

        self.cache = apt.Cache(memonly=True)
        self.apt_pkg = apt_pkg
        self.native = apt_pkg.config.find("APT::Architecture")
        self.architectures = tuple(dict.fromkeys((self.native, *apt_pkg.get_architectures())))

    def status(self, spec: str) -> Status:
        dependency = _parse_dependency(spec)
        # Query architecture-qualified keys too. The bare key denotes APT's
        # default architecture and may omit providers from other architectures.
        keys = (dependency.name, *(f"{dependency.name}:{arch}" for arch in self.architectures))
        direct = {}
        providers = {}
        for key in keys:
            package = self.cache.get(key)
            if package is not None:
                direct[package.fullname] = package
            for provider in self.cache.get_providing_packages(key, candidate_only=False, include_nonvirtual=True):
                providers[provider.fullname] = provider

        exists = False
        available = False
        for provider_match, packages in ((False, direct), (True, providers)):
            for package in packages.values():
                for installed, version in ((True, package.installed), (False, package.candidate)):
                    if version is None or (not installed and version.policy_priority <= 0):
                        continue
                    multi_arch = version.record.get("Multi-Arch", "")
                    qualifier = dependency.architecture
                    target = self.native if qualifier in (None, "native") else qualifier
                    if qualifier == "any":
                        if multi_arch != "allowed":
                            continue
                    elif version.architecture not in ("all", target) and (
                        qualifier is not None or multi_arch != "foreign"
                    ):
                        continue

                    effective_versions = (version.version,)
                    if provider_match:
                        provided = version.record.get("Provides", "")
                        effective_versions = tuple(
                            provided_version
                            for alternatives in self.apt_pkg.parse_depends(provided, False)
                            for name, provided_version, _ in alternatives
                            if name.partition(":")[0] == dependency.name
                        )
                    if not effective_versions:
                        continue
                    exists = True
                    if dependency.operator and dependency.version and not any(
                        provided and _COMPARE[dependency.operator](
                            self.apt_pkg.version_compare(provided, dependency.version), 0,
                        )
                        for provided in effective_versions
                    ):
                        continue
                    if installed:
                        return "installed"
                    available = True
        if available:
            return "available"
        return "unsatisfied" if exists else "missing"

    def choose(self, alternatives: Iterable[str]) -> str | None:
        first_available = None
        for spec in alternatives:
            status = self.status(spec)
            if status == "installed":
                return spec
            if status == "available" and first_available is None:
                first_available = spec
        return first_available

    def installed_size(self, name: str) -> int | None:
        package = self.cache.get(name)
        return package.installed.installed_size if package is not None and package.installed else None

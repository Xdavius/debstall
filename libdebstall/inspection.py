# SPDX-License-Identifier: GPL-3.0-or-later
"""Read package details from tracked records and the dpkg database."""

from pathlib import Path
import re
import shlex
import subprocess

_PACKAGE = re.compile(r"[a-z0-9][a-z0-9+.-]*")


def _record(metadata: Path, name: str) -> tuple[str, dict[str, str]]:
    if not _PACKAGE.fullmatch(name):
        raise ValueError("Invalid recipe identifier.")
    record = metadata / name
    if record.is_symlink() or not record.is_file():
        raise LookupError(name)
    fields = {}
    for line in record.read_text(encoding="utf-8", errors="replace").splitlines():
        key, separator, value = line.partition("=")
        if not separator or not key.strip():
            continue
        key = key.split()[-1]
        if key in ("_pacdeps", "_mask") and value.startswith("(") and value.endswith(")"):
            try:
                fields[key] = " ".join(re.sub(r"^\[[0-9]+\]=", "", item) for item in shlex.split(value[1:-1]))
            except ValueError:
                continue
        elif value.startswith('"') and value.endswith('"'):
            fields[key] = value[1:-1]
        elif key == "_upgrade" and value in ("true", "false"):
            fields[key] = value
    binary = fields.get("_gives") or fields.get("_name", "")
    if not _PACKAGE.fullmatch(binary):
        raise ValueError("Invalid binary name in the Debstall record.")
    return binary, fields


def installed_files(metadata: Path, name: str) -> list[str]:
    binary, _ = _record(metadata, name)
    return sorted(subprocess.check_output(["dpkg-query", "--listfiles", "--", binary], text=True).splitlines())


def installed_info(metadata: Path, name: str) -> dict[str, str]:
    binary, fields = _record(metadata, name)
    tags = ("db:Status-Status", "Package", "Version", "License", "Maintainer", "Depends",
            "Modified-By-Debstall", "Modified-By-Pacstall", "Description")
    output = subprocess.check_output(
        ["dpkg-query", "-W", "-f=" + "\\t".join("${" + tag + "}" for tag in tags), "--", binary], text=True,
    )
    status, package, version, license_name, maintainer, depends, modified, legacy_modified, description = (
        output.split("\t", len(tags) - 1)
    )
    if status != "installed":
        raise LookupError(name)
    apt_repository = fields.get("_apt_repo_uri", "")
    return dict(
        name=package, base=fields.get("_pkgbase", ""), version=version,
        pacversion=version if apt_repository else fields.get("_version", version),
        size=fields.get("_install_size", ""), description=description,
        date_installed=fields.get("_date", ""), apt_repository=apt_repository,
        homepage=fields.get("_homepage", ""), license=license_name.replace(",", ""),
        remote_repo=fields.get("_remoterepo", ""), mask=fields.get("_mask", ""),
        maintainer=maintainer, recipe_dependencies=fields.get("_pacdeps", ""),
        dependencies=depends.replace(",", ""),
        install_type="installed as dependency" if fields.get("_pacstall_depends") else "explicitly installed",
        upg="hold" if fields.get("_upgrade") == "false" else "",
        mbp="yes" if (modified or legacy_modified) == "yes" else "no",
    )

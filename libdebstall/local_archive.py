# SPDX-License-Identifier: GPL-3.0-or-later
"""Publish verified Debian artifacts to the local, signed APT archive."""

from collections.abc import Iterable
from datetime import datetime, timezone
from email.utils import format_datetime
import fcntl
from hashlib import file_digest, sha256
import os
from pathlib import Path
import re
import shutil
from stat import S_ISREG
import subprocess
from tempfile import NamedTemporaryFile, TemporaryDirectory

from .apt_backend import update_indexes
from .state import _write

_FIELDS = ("Package", "Version", "Architecture")
_GENERATED = {"filename", "size", "md5sum", "sha1", "sha256", "sha512"}
_ORIGIN = "Debstall Local"


def _key(control: str) -> tuple[str, str, str]:
    fields = dict(line.split(": ", 1) for line in control.splitlines() if re.match(r"^\w+: ", line))
    name, version, arch = (fields.get(field, "") for field in _FIELDS)
    if not (
        re.fullmatch(r"[a-z0-9][a-z0-9+.-]+", name)
        and re.fullmatch(r"[0-9][a-zA-Z0-9:.+~_-]*", version)
        and re.fullmatch(r"[a-z0-9][a-z0-9-]*", arch)
    ):
        raise ValueError("Invalid binary package identity in the APT archive.")
    return name, version, arch


def _add_package(archive: Path, artifact: Path) -> tuple[tuple[str, str, str], str]:
    fd = os.open(artifact, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as source, NamedTemporaryFile(dir=archive, suffix=".deb") as snapshot:
        if not S_ISREG(os.fstat(source.fileno()).st_mode):
            raise ValueError(f"Invalid APT archive artifact: {artifact}")
        shutil.copyfileobj(source, snapshot)
        snapshot.flush()
        snapshot.seek(0)
        digest = file_digest(snapshot, "sha256").hexdigest()
        size = os.fstat(snapshot.fileno()).st_size
        control = subprocess.check_output(["dpkg-deb", "--field", snapshot.name], text=True)
        key = _key(control)
        filename = f"pool/{digest}.deb"
        destination = archive / filename
        if not destination.exists():
            os.fchmod(snapshot.fileno(), 0o644)
            os.fsync(snapshot.fileno())
            os.link(snapshot.name, destination)
    lines = []
    omit = False
    for line in control.strip().splitlines():
        if not line.startswith((" ", "\t")):
            omit = line.split(":", 1)[0].lower() in _GENERATED
        if not omit:
            lines.append(line)
    return key, "\n".join((*lines, f"Filename: {filename}", f"Size: {size}", f"SHA256: {digest}"))


def publish_local_archive(
    artifacts: Iterable[Path], *, archive: Path = Path("/var/lib/debstall/apt"),
    apt_config: Path = Path("/etc/apt"),
) -> None:
    """Keep immutable artifacts and publish a signed index for APT to reuse."""
    if os.geteuid() != 0:
        raise PermissionError("Publishing the local APT archive requires root.")
    archive.mkdir(mode=0o755, parents=True, exist_ok=True)
    archive.chmod(0o755)
    pool = archive / "pool"
    pool.mkdir(mode=0o755, exist_ok=True)
    pool.chmod(0o755)
    with (archive / ".lock").open("ab") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        index = archive / "Packages"
        records = {
            _key(record): record
            for record in index.read_text(encoding="utf-8").split("\n\n")
            if record.strip()
        } if index.exists() else {}
        for artifact in artifacts:
            key, record = _add_package(archive, artifact)
            records[key] = record
        if not records:
            raise ValueError("No packages to publish in the local APT archive.")
        packages = "".join(f"{records[key]}\n\n" for key in sorted(records))
        data = packages.encode("utf-8")
        architectures = " ".join(sorted({key[2] for key in records}))
        release = (
            f"Origin: {_ORIGIN}\nLabel: {_ORIGIN}\nSuite: debstall-local\n"
            f"Codename: debstall-local\nDate: {format_datetime(datetime.now(timezone.utc), usegmt=True)}\n"
            f"Architectures: {architectures}\nAcquire-By-Hash: yes\n"
            f"SHA256:\n {sha256(data).hexdigest()} {len(data)} Packages\n"
        )
        signing_home = archive / ".signing"
        signing_home.mkdir(mode=0o700, exist_ok=True)
        gpg = ["gpg", "--homedir", str(signing_home), "--batch", "--no-tty"]
        keys = subprocess.check_output([*gpg, "--with-colons", "--list-secret-keys"], text=True)
        if not any(line.startswith("sec:") for line in keys.splitlines()):
            subprocess.run(
                [*gpg, "--pinentry-mode", "loopback", "--passphrase", "",
                 "--quick-generate-key", "Debstall Local Archive", "ed25519", "sign", "0"],
                check=True,
            )
        with TemporaryDirectory(dir=archive) as tmp:
            working = Path(tmp)
            signed = working / "InRelease"
            subprocess.run(
                [*gpg, "--digest-algo", "SHA256", "--output", str(signed), "--clearsign"],
                input=release, text=True, check=True,
            )
            keyring = archive / "keyring.gpg"
            public = working / "keyring.gpg"
            subprocess.run([*gpg, "--output", str(public), "--export"], check=True)
            if not keyring.exists() or keyring.read_bytes() != public.read_bytes():
                public.chmod(0o644)
                public.replace(keyring)
            by_hash = archive / "by-hash/SHA256"
            by_hash.mkdir(mode=0o755, parents=True, exist_ok=True)
            by_hash.parent.chmod(0o755)
            by_hash.chmod(0o755)
            _write(by_hash / sha256(data).hexdigest(), packages)
            _write(index, packages)
            _write(archive / "InRelease", signed.read_text(encoding="utf-8"))
        sources = apt_config / "sources.list.d/debstall-local.list"
        _write(sources, f"deb [signed-by={keyring}] file:{archive} ./\n")
        _write(apt_config / "preferences.d/debstall-local", f"Package: *\nPin: release o={_ORIGIN}\nPin-Priority: 100\n")
        update_indexes(sources)

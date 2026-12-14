# SPDX-License-Identifier: GPL-3.0-or-later
"""Render inventory data for the Bash CLI during the migration."""

import locale
from pathlib import Path
import subprocess
import sys

# The existing installer ships the CLI adapter next to the library.
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from libdebstall import list_installed, list_masks, list_metadata_names


def main(mode: str, metadata_dir: Path, target: str = "") -> int:
    try:
        if mode == "flat":
            names = list_metadata_names(metadata_dir)
            locale.setlocale(locale.LC_COLLATE, "")
            for name in sorted(names, key=locale.strxfrm):
                print(name)
            return 0 if names else 1

        if mode == "has-name":
            return 0 if target in list_metadata_names(metadata_dir) else 1
        if mode in ("masks", "mask-owner"):
            for name, owner in list_masks(metadata_dir):
                if mode == "masks":
                    print(name)
                elif name == target:
                    print(owner)
                    return 0
            return 1 if mode == "mask-owner" else 0

        groups = list_installed(metadata_dir)
        for group in groups:
            if mode == "groups":
                print(group.name)
            for package in group.packages:
                if mode == "groups":
                    print(f"  {package.spec}  {package.version}")
                else:
                    print(group.name, package.metadata_name, package.spec, package.version, sep="\t")
        return 0 if mode == "members" or groups else 1
    except subprocess.CalledProcessError as error:
        print(error.stderr or str(error), file=sys.stderr, end="" if error.stderr else "\n")
        return 1
    except OSError as error:
        print(error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1], Path(sys.argv[2]), *sys.argv[3:]))

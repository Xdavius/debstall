# SPDX-License-Identifier: GPL-3.0-or-later
"""Expose catalog search to the Bash CLI during the migration."""

from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from libdebstall import RecipeDetails, get_recipe_details, search


def main(mode: str, catalog: str, pattern: str, masked: list[str]) -> int:
    try:
        if mode == "details":
            details = get_recipe_details(catalog, pattern)
            if isinstance(details, RecipeDetails):
                print("\n".join(details.lines))
                return 0
            return 1
        result = search(
            (catalog,), pattern, masked=set(masked), by_description=mode == "description",
        )
    except subprocess.CalledProcessError as error:
        print(error.stderr or str(error), file=sys.stderr, end="" if error.stderr else "\n")
        return 1
    except OSError as error:
        print(error, file=sys.stderr)
        return 1

    for match in result.matches:
        if match.description is None:
            print(match.identifier)
        else:
            print(match.identifier, match.description, sep="\t")
    return 0 if result.matches else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4:]))

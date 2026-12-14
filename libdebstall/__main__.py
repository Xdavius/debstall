# SPDX-License-Identifier: GPL-3.0-or-later
"""Start the engine protocol without the terminal frontend."""

import argparse
import os
from pathlib import Path
import sys

from .protocol import ProtocolConfig, serve


def main() -> None:
    data = Path(__file__).resolve().parents[1]
    runner = data / "scripts/clean-build.sh"
    if not runner.is_file():
        runner = data / "misc/scripts/clean-build.sh"
    if sys.argv[1:2] == ["--clean-build"]:
        os.execv("/bin/bash", ["bash", str(runner), *sys.argv[2:]])
    argparse.ArgumentParser(description="Run the Debstall JSON Lines engine.").parse_args()
    serve(sys.stdin, sys.stdout, ProtocolConfig(Path("/var/lib/debstall/metadata"), data, runner=runner))


if __name__ == "__main__":
    main()

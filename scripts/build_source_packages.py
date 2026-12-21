#!/usr/bin/env python3
"""Build Taskalisk's Cargo source package closure."""
import argparse
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.parse_args()
    return subprocess.run(
        ["cargo", "package", "--workspace", "--locked", "--offline"], cwd=ROOT, check=False,
    ).returncode


if __name__ == "__main__":
    raise SystemExit(main())

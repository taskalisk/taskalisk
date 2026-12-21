"""Offline observation boundaries for RFC 0022 TP06, limited to disposable fixtures."""

import hashlib
import importlib
import json
import os
import re
import shutil
import subprocess
from pathlib import Path

VALIDATOR = Path(__file__).resolve().parent / "vendor/parley/parley_emit.py"


def _git(git: str, root: Path, *args: str) -> bytes:
    # Do not let a surrounding hook or checkout redirect the fixture's refs.
    env = {
        "PATH": str(Path(git).parent),
        "HOME": str(root),
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": os.devnull,
        "GIT_NO_REPLACE_OBJECTS": "1",
        "GIT_TERMINAL_PROMPT": "0",
        "LC_ALL": "C",
    }
    try:
        return subprocess.run(
            [git, *args],
            cwd=root,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=10,
            check=True,
        ).stdout
    except (OSError, subprocess.SubprocessError) as error:
        raise RuntimeError("incomplete merge base") from error


def review_diff(root: Path, *, base: str, head: str, tools: str) -> tuple[str, bytes]:
    """Return the unique merge base and the exact candidate-side paths."""
    git = shutil.which("git", path=tools)
    if git is None:
        raise RuntimeError("missing git")
    for oid in (base, head):
        if not re.fullmatch(r"[0-9a-f]{40}(?:[0-9a-f]{24})?", oid):
            raise RuntimeError("incomplete merge base")
    if _git(git, root, "rev-parse", "--is-shallow-repository").strip() != b"false":
        raise RuntimeError("shallow history")
    if _git(git, root, "rev-parse", "HEAD").strip() != head.encode("ascii"):
        raise RuntimeError("wrong checkout")
    bases = _git(git, root, "merge-base", "--all", base, head).splitlines()
    if len(bases) != 1:
        raise RuntimeError("incomplete merge base")
    common = bases[0].decode("ascii")
    paths = _git(
        git,
        root,
        "diff",
        "--no-ext-diff",
        "--no-renames",
        "--name-only",
        "-z",
        common,
        head,
        "--",
    )
    return common, paths


def check_manifest(
    manifest: object, *, schema: Path, validator: Path = VALIDATOR
) -> str:
    """Check the selected schema with the pinned, standard-library Parley validator."""
    try:
        digest = hashlib.sha256(validator.read_bytes()).hexdigest()
        pin = json.loads(VALIDATOR.with_suffix(".pin.json").read_bytes())
    except (OSError, ValueError) as error:
        raise RuntimeError("unavailable validator") from error
    if validator != VALIDATOR or digest != pin["sha256"]:
        raise RuntimeError("unpinned validator")
    try:
        document = json.loads(schema.read_bytes())
    except (OSError, ValueError) as error:
        raise RuntimeError("unavailable schema") from error
    checker = importlib.import_module("vendor.parley.parley_emit")
    if Path(checker.__file__).resolve() != validator:
        raise RuntimeError("unpinned validator")
    if not checker.check_record(manifest, document).ok:
        raise RuntimeError("invalid manifest")
    return "valid"


def check_runtime(tools: str) -> None:
    """Detect a development executable on the artifact-only PATH without running it."""
    for name in ("wesley", "wesley-parley-vous", "axio", "cargo", "rustc"):
        if shutil.which(name, path=tools) is not None:
            raise RuntimeError(f"forbidden tool: {name}")

"""Offline observation boundaries for RFC 0022 TP06."""

from pathlib import Path


def review_diff(root: Path, *, base: str, head: str, tools: str) -> tuple[str, bytes]:
    return "", b""


def check_manifest(
    manifest: object, *, schema: Path, validator: Path = Path("parley_emit.py")
) -> str:
    return ""


def check_runtime(tools: str) -> None:
    pass

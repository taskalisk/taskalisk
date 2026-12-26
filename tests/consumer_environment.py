"""Runtime search path for extracted skill tests."""

from pathlib import Path


def subject_environment(directory: Path) -> dict[str, str]:
    """Refuse a checkout, another executable or a link in the subject PATH."""
    files = list(directory.iterdir())
    if (
        not directory.is_absolute()
        or directory.is_symlink()
        or len(files) != 1
        or files[0].name not in {"taskalisk", "taskalisk.exe"}
        or files[0].is_symlink()
        or not files[0].is_file()
    ):
        raise ValueError("expected an isolated Taskalisk executable directory")
    return {"PATH": str(directory)}


def verify_missing_executable(
    command: list[str], expected: Path, error: FileNotFoundError
) -> None:
    """Check the actual attempted path even when CreateProcess omits a filename."""
    if (
        command[0] != str(expected)
        or not expected.is_absolute()
        or not expected.parent.is_dir()
    ):
        raise AssertionError("wrong executable or missing parent")
    if expected.exists() or expected.is_symlink():
        raise AssertionError("expected the executable to be absent")
    if error.filename is not None and error.filename != str(expected):
        raise AssertionError("failure names a different executable")

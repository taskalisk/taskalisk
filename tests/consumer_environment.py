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

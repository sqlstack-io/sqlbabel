"""A copy of the repository's walled crates, to edit and check."""

from __future__ import annotations

import shutil
from pathlib import Path

from scripts.tree_walls._helpers.crates import walled_crates
from scripts.tree_walls.main.check import run_tree_wall_check

REPOSITORY: Path = Path(__file__).resolve().parents[4]
READER: str = "crates/sqlbabel-read-snowflake"
WRITER: str = "crates/sqlbabel-write-databricks"
TREE: str = "crates/sqlbabel-tree"


def copy_walls(root: Path) -> None:
    """Copy the walled crates and the files the check reads beside them."""
    for name in ("Cargo.toml", "Cargo.lock", ".cargo/config.toml"):
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(REPOSITORY / name, root / name)
    for crate in walled_crates():
        shutil.copytree(REPOSITORY / "crates" / crate.name, root / "crates" / crate.name)


def edit(*, root: Path, path: str, old: str, new: str) -> None:
    """Replace `old` with `new` in `path`, which starts empty when it does not exist."""
    file: Path = root / path
    file.parent.mkdir(parents=True, exist_ok=True)
    file.touch()
    text: str = file.read_text(encoding="utf-8")
    assert old in text, f"{old!r} is not in {path}"
    file.write_text(text.replace(old, new, 1), encoding="utf-8")


def remove(*, root: Path, paths: tuple[str, ...]) -> None:
    """Delete each folder in `paths`."""
    for path in paths:
        shutil.rmtree(root / path)


def link(*, root: Path, paths: tuple[str, ...]) -> None:
    """Make each of `paths` a link to the tree crate."""
    for path in paths:
        (root / path).symlink_to(root / TREE)


def check(root: Path) -> int:
    """Run the check over `root`."""
    return run_tree_wall_check(["--root", str(root)])

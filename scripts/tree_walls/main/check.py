"""Tree wall check entry point."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from scripts.tree_walls._helpers.crates import walled_crates
from scripts.tree_walls._helpers.files import file_problems
from scripts.tree_walls._helpers.manifests import (
    manifest_problems,
    package_problems,
    reach_problems,
    workspace_problems,
)
from scripts.tree_walls.models import WalledCrate


def run_tree_wall_check(argv: list[str] | None = None) -> int:
    """Fail when a tree, reader or writer crate can reach code or data it must not."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path.cwd())
    root: Path = parser.parse_args(argv).root
    crates: tuple[WalledCrate, ...] = walled_crates()
    problems: list[str] = workspace_problems(root=root, crates=crates)
    problems += package_problems(root=root, crates=crates)
    for crate in crates:
        problems += manifest_problems(root=root, crate=crate)
        problems += file_problems(root=root, crate=crate)
    problems += reach_problems(root=root, crates=crates)
    for problem in problems:
        print(f"tree walls: {problem}", file=sys.stderr)
    print(
        f"tree walls: {'FAILED' if problems else 'passed'}, {len(crates)} crates", file=sys.stderr
    )
    return 1 if problems else 0

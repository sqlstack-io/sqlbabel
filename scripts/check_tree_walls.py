"""Direct wrapper for the tree wall check."""

from __future__ import annotations

from scripts.tree_walls.main.check import run_tree_wall_check


def main(argv: list[str] | None = None) -> int:
    """Fail when a tree, reader or writer crate can reach code or data it must not."""
    return run_tree_wall_check(argv)


if __name__ == "__main__":
    raise SystemExit(main())

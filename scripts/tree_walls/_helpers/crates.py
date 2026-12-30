"""The thirteen walled crates."""

from __future__ import annotations

from scripts.tree_walls.constants import (
    READER_DEPENDENCIES,
    READER_PARTS,
    READER_PREFIX,
    STANDARD_PARTS,
    TREE_CRATE,
    WAREHOUSES,
    WRITER_DEPENDENCIES,
    WRITER_PARTS,
    WRITER_PREFIX,
)
from scripts.tree_walls.models import WalledCrate


def walled_crates() -> tuple[WalledCrate, ...]:
    """The tree, then a reader and a writer for every warehouse."""
    tree: WalledCrate = WalledCrate(TREE_CRATE, frozenset(), STANDARD_PARTS)
    readers: list[WalledCrate] = [
        WalledCrate(f"{READER_PREFIX}{warehouse}", READER_DEPENDENCIES, READER_PARTS)
        for warehouse in WAREHOUSES
    ]
    writers: list[WalledCrate] = [
        WalledCrate(f"{WRITER_PREFIX}{warehouse}", WRITER_DEPENDENCIES, WRITER_PARTS)
        for warehouse in WAREHOUSES
    ]
    return (tree, *readers, *writers)

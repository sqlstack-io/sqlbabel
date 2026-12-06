"""The form-id keys a dialect's constants write, and the form ids its catalogue lists."""

from __future__ import annotations

import tomllib
from collections.abc import Mapping
from pathlib import Path
from types import ModuleType

from scripts.grammar_obligations.constants import CATALOGUE_GLOB


def form_key_tables(*, module: ModuleType, prefix: str) -> dict[str, list[str]]:
    """Every table of `module` keyed by form ids under `prefix`, with those keys as written."""
    tables: dict[str, list[str]] = {}
    for name, table in vars(module).items():
        if not isinstance(table, Mapping):
            continue
        keys: list[str] = [key for key in table if isinstance(key, str) and key.startswith(prefix)]
        if keys:
            tables[name] = keys
    return tables


def catalogue_ids(root: Path) -> set[str]:
    """Every form id the catalogue under `root` lists."""
    ids: set[str] = set()
    for path in sorted((root / "catalogue").glob(CATALOGUE_GLOB)):
        ids.update(row["id"] for row in tomllib.loads(path.read_text()).get("form", []))
    return ids

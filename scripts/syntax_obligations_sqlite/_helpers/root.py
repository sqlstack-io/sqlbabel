"""The root a build plans from, and every family's obligations and cases planned from it."""

from __future__ import annotations

import shutil
import tomllib
from pathlib import Path

from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, ReceiptView
from scripts.grammar_obligations.types import Row
from scripts.syntax_obligations_sqlite._helpers.adapt import retired_ids, sqlite_config
from scripts.syntax_obligations_sqlite._helpers.cases import family_rows, receipt_view
from scripts.syntax_obligations_sqlite.constants import (
    CASES_DIR,
    FAMILIES,
    OBLIGATIONS_DIR,
    RECEIPTS_DIR,
)


def _issued_ids(root: Path) -> set[str]:
    """Every obligation id written under the root's obligations/."""
    issued: set[str] = set()
    for family in FAMILIES:
        path: Path = root / OBLIGATIONS_DIR / f"{family}.toml"
        if not path.exists():
            continue
        rows: list[dict[str, object]] = tomllib.loads(path.read_text()).get("obligation", [])
        issued.update(str(row["id"]) for row in rows)
    return issued


def merged_root(*, root: Path, evidence: Path, into: Path) -> Path:
    """The root with the evidence's receipts and cases in place of its own, or the root itself."""
    if evidence == root:
        return root
    merged: Path = into / "root"
    shutil.copytree(root, merged)
    for name in (RECEIPTS_DIR, CASES_DIR):
        shutil.rmtree(merged / name, ignore_errors=True)
        if (evidence / name).is_dir():
            shutil.copytree(evidence / name, merged / name)
    return merged


def planned_families(root: Path) -> dict[str, tuple[list[Row], list[Row]]]:
    """Every family's obligations and cases, refusing an id retired and issued, or lost."""
    previous: set[str] = _issued_ids(root)
    config: DialectConfig = sqlite_config()
    receipts: ReceiptView = receipt_view(root / RECEIPTS_DIR)
    planned: dict[str, tuple[list[Row], list[Row]]] = {
        family: family_rows(config=config, root=root, family=family, receipts=receipts)
        for family in FAMILIES
    }
    issued: set[str] = set()
    for rows, _ in planned.values():
        issued.update(str(row["id"]) for row in rows)
    retired: set[str] = retired_ids(root)
    reissued: set[str] = retired & issued
    if reissued:
        raise ObligationError(f"retired obligation ids issued again: {sorted(reissued)}")
    vanished: set[str] = previous - issued - retired
    if vanished:
        raise ObligationError(
            f"obligation ids would leave the root without a tombstone: {sorted(vanished)}"
        )
    return planned

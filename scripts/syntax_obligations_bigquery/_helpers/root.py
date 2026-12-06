"""The planned root: every family's rows and cases, checked against the written root, written."""

from __future__ import annotations

import json
import shutil
import tempfile
import tomllib
from pathlib import Path

from scripts.grammar_obligations._helpers.shared_state import isolated_shared_state
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import ReceiptView
from scripts.syntax_obligations_bigquery._helpers.adapt import bigquery_config, retired_ids
from scripts.syntax_obligations_bigquery._helpers.cases import (
    family_rows,
    receipt_view,
    write_family,
)
from scripts.syntax_obligations_bigquery.constants import (
    CASES_DIR,
    FAMILIES,
    OBLIGATIONS_DIR,
    RECEIPTS_DIR,
)
from scripts.syntax_obligations_bigquery.models import FamilyPlan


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


def plan(root: Path) -> dict[str, FamilyPlan]:
    """Every family's obligation rows and cases, as the build would write them."""
    with isolated_shared_state():
        config, withdrawn = bigquery_config(root)
        receipts: ReceiptView = receipt_view(root / RECEIPTS_DIR)
        return {
            family: family_rows(
                config=config,
                root=root,
                family=family,
                receipts=receipts,
                withdrawn=withdrawn,
            )
            for family in FAMILIES
        }


def refuse_vanished(*, root: Path, planned: dict[str, FamilyPlan]) -> None:
    """Refuse, before writing, a retired id issued again or an issued id with no tombstone."""
    issued: set[str] = set()
    for found in planned.values():
        issued.update(str(row["id"]) for row in found.rows)
    retired: set[str] = retired_ids(root)
    reissued: set[str] = retired & issued
    if reissued:
        raise ObligationError(f"retired obligation ids issued again: {sorted(reissued)}")
    vanished: set[str] = _issued_ids(root) - issued - retired
    if vanished:
        raise ObligationError(
            f"obligation ids would leave the root without a tombstone: {sorted(vanished)}"
        )


def stale_files(*, root: Path, evidence: Path) -> list[Path]:
    """Committed obligations and evidence cases differing from the build without its parser gate."""
    with tempfile.TemporaryDirectory() as directory:
        merged: Path = Path(directory) / "root"
        shutil.copytree(root, merged)
        for entry in evidence.iterdir():
            target: Path = merged / entry.name
            shutil.rmtree(target, ignore_errors=True)
            if entry.is_dir():
                shutil.copytree(entry, target)
            else:
                shutil.copyfile(entry, target)
        planned: dict[str, FamilyPlan] = plan(merged)
        refuse_vanished(root=merged, planned=planned)
        written: Path = Path(directory) / "written"
        for family, found in planned.items():
            write_family(root=written, family=family, rows=found.rows, cases=found.cases)
        expected: dict[Path, Path] = {}
        for family in FAMILIES:
            obligations: Path = Path(OBLIGATIONS_DIR) / f"{family}.toml"
            cases: Path = Path(CASES_DIR) / f"{family}.jsonl"
            expected[root / obligations] = written / obligations
            expected[evidence / cases] = written / cases
        differing: list[Path] = [
            path
            for path, built in expected.items()
            if not path.exists() or path.read_bytes() != built.read_bytes()
        ]
    committed: list[Path] = [
        *(root / OBLIGATIONS_DIR).rglob("*"),
        *(evidence / CASES_DIR).rglob("*"),
    ]
    stray: list[Path] = [path for path in committed if path.is_file() and path not in expected]
    return sorted(differing + stray)


def write_root(*, root: Path, planned: dict[str, FamilyPlan]) -> None:
    """Write each family's obligations and cases, reporting their counts."""
    for family, found in planned.items():
        write_family(root=root, family=family, rows=found.rows, cases=found.cases)
        print(
            json.dumps(
                {"family": family, "obligations": len(found.rows), "cases": len(found.cases)}
            )
        )

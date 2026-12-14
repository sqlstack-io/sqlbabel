"""Fixtures for the stable obligation id tests, shared by the PostgreSQL and SQLite builds."""

from __future__ import annotations

import json
import tomllib
from collections.abc import Callable
from pathlib import Path
from typing import Any

from scripts.translation_obligations_databricks.main.build import run_build as databricks_build
from scripts.translation_obligations_postgres.main.build import run_build as postgres_build
from scripts.translation_obligations_sqlite.main.build import run_build as sqlite_build
from tests.unit.scripts.translation_obligations_databricks.helpers import (
    small_root as databricks_root,
)

FORM: str = "functions.abs"
CATALOGUE: str = f'[[form]]\nid = "{FORM}"\nstatus = "catalogued"\n'
CASE_FILE: str = f"""
construct = "{FORM}"

[[case]]
id = "t001"
description = "types"
columns = [{{ name = "x1", type = "integer" }}]
tags = ["type-combination"]

[[case]]
id = "t002"
description = "null"
columns = [{{ name = "x1", type = "integer" }}]
tags = ["null"]

[[case]]
id = "t003"
description = "other types"
columns = [{{ name = "x1", type = "text" }}]
tags = ["type-combination"]
"""
EARLY_CASE: str = f"""
construct = "{FORM}"

[[case]]
id = "h001"
description = "a hand-written case whose file sorts before the generated one"
columns = [{{ name = "x1", type = "real" }}]
tags = ["type-combination", "hand-written"]
"""
FIRST: str = "cases/translation/functions/abs.toml#t001"
NULL: str = "cases/translation/functions/abs.toml#t002"
OTHER: str = "cases/translation/functions/abs.toml#t003"
EARLY: str = "cases/translation/functions/abs.early.hand.toml#h001"
EVERY_KEPT: tuple[tuple[str, tuple[str, ...]], ...] = (
    (f"{FORM}.t004", (EARLY,)),
    (f"{FORM}.t001", (FIRST,)),
    (f"{FORM}.t002", (NULL,)),
    (f"{FORM}.t003", (OTHER,)),
)
PAST_RETIRED: tuple[tuple[str, tuple[str, ...]], ...] = (
    (f"{FORM}.t005", (EARLY,)),
    (f"{FORM}.t001", (FIRST,)),
    (f"{FORM}.t002", (NULL,)),
    (f"{FORM}.t003", (OTHER,)),
)
PAST_DROPPED: tuple[tuple[str, tuple[str, ...]], ...] = (
    (f"{FORM}.t004", (EARLY,)),
    (f"{FORM}.t001", (FIRST,)),
    (f"{FORM}.t003", (OTHER,)),
)
BUILDS: dict[str, tuple[Callable[[list[str] | None], int], tuple[str, ...]]] = {
    "postgres": (postgres_build, ("--declared", "{root}/absent.toml")),
    "sqlite": (sqlite_build, ()),
}


def small_root(*, root: Path, extra: tuple[str, ...]) -> tuple[list[str], Path]:
    """Build arguments over a catalogue and one form's cases under `root`, and the output."""
    catalogue: Path = root / "catalogue"
    functions: Path = root / "cases" / "translation" / "functions"
    functions.mkdir(parents=True)
    catalogue.mkdir()
    (catalogue / "functions.toml").write_text(CATALOGUE)
    (functions / "abs.toml").write_text(CASE_FILE)
    out: Path = root / "out"
    arguments: list[str] = ["--cases", str(root / "cases"), "--catalogue", str(catalogue)]
    arguments += ["--out", str(out)]
    arguments += [item.format(root=root) for item in extra]
    return arguments, out


def add_early_case(*, root: Path, null_tags: str) -> None:
    """Add a case whose reference sorts first, and retag the NULL case with `null_tags`."""
    functions: Path = root / "cases" / "translation" / "functions"
    (functions / "abs.early.hand.toml").write_text(EARLY_CASE)
    generated: Path = functions / "abs.toml"
    generated.write_text(generated.read_text().replace('tags = ["null"]', f"tags = {null_tags}"))


def retired_list(*, root: Path, ids: tuple[str, ...]) -> list[str]:
    """Build arguments naming a retired list that withdraws `ids`."""
    retired: Path = root / "retired.toml"
    retired.write_text(
        "".join(
            f'[[retired]]\nid = "{obligation_id}"\nform = "{FORM}"\nreason = "r"\n'
            for obligation_id in ids
        )
    )
    return ["--retired", str(retired)]


LABELLED: str = "translation/functions/abs.toml#t009"


def paired_root(*, root: Path, query: str) -> tuple[list[str], Path]:
    """An error and two row receipts, one with a different column type."""
    arguments, out = small_root(root=root, extra=("--declared", "{root}/absent.toml"))
    cases: Path = root / FIRST.split("#")[0]
    text: str = CASE_FILE.replace('["null"]', '["type-combination"]')
    original: str = "SELECT ABS(x1) FROM input"
    receipts: Path = root / "receipts"
    receipts.mkdir()
    listed: list[dict[str, str]] = []
    for case_id, outcome, sql in (
        ("t001", "error", original),
        ("t002", "rows", query),
        ("t003", "rows", original),
    ):
        text = text.replace(f'id = "{case_id}"', f'id = "{case_id}"\nquery = "{sql}"')
        listed.append(
            {"case_reference": f"translation/functions/abs.toml#{case_id}", "case_hash": case_id}
        )
        (receipts / f"{case_id}.json").write_text(json.dumps({"outcome": outcome}))
    cases.write_text(text)
    hashes: Path = root / "hashes.json"
    hashes.write_text(json.dumps(listed))
    return [*arguments, "--hashes", str(hashes), "--receipts", str(receipts)], out


def postgres_receipt_root(*, root: Path) -> tuple[list[str], Path]:
    """PostgreSQL build arguments over one form's cases under `root`, and the output."""
    return small_root(root=root, extra=("--declared", "{root}/absent.toml"))


def databricks_receipt_root(*, root: Path) -> tuple[list[str], Path]:
    """Databricks build arguments over one form's cases under `root`, and the output."""
    catalogue, cases, out = databricks_root(root=root)
    arguments: list[str] = ["--cases", str(cases), "--catalogue", str(catalogue), "--out", str(out)]
    return [*arguments, "--grammar", str(root / "absent.toml")], out


RECEIPT_ROOTS: dict[str, Callable[..., tuple[list[str], Path]]] = {
    "databricks": databricks_receipt_root,
    "postgres": postgres_receipt_root,
}
RECEIPT_BUILDS: dict[str, Callable[[list[str] | None], int]] = {
    "databricks": databricks_build,
    "postgres": postgres_build,
}


def labelled_case(*, root: Path, tags: str, source: str, receipt_hash: str) -> list[str]:
    """Add case t009 tagged `tags` with hash h9, and a `source` receipt for `receipt_hash`."""
    generated: Path = root / "cases" / LABELLED.split("#")[0]
    generated.write_text(
        generated.read_text()
        + f'\n[[case]]\nid = "t009"\ndescription = "d"\ncolumns = []\ntags = {tags}\n'
    )
    hashes: Path = root / "hashes.json"
    receipts: Path = root / "receipts"
    receipts.mkdir()
    listed: list[dict[str, str]] = [
        {"case_reference": "x.toml#t1", "case_hash": "h8"},
        {"case_reference": LABELLED, "case_hash": "h9"},
    ]
    hashes.write_text(json.dumps(listed))
    (receipts / f"{receipt_hash}.json").write_text(json.dumps({"outcome": source}))
    return ["--hashes", str(hashes), "--receipts", str(receipts)]


def labelled_kind(*, out: Path) -> object:
    """The kind of the one obligation citing case t009 in the written functions file."""
    rows: list[dict[str, Any]] = tomllib.loads((out / "functions.toml").read_text())["obligation"]
    kinds: dict[tuple[str, ...], object] = {tuple(row["cases"]): row["kind"] for row in rows}
    return kinds[(f"cases/{LABELLED}",)]

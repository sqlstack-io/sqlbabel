"""Validate every relation before starting a recording session."""

from __future__ import annotations

import json
import re
from pathlib import Path

from scripts.databricks_receipts._helpers.rows import row_of, texts_of
from scripts.databricks_receipts.exceptions import RefereeError
from scripts.databricks_receipts.types import Row
from scripts.databricks_results.constants import (
    CREATE,
    DEFAULTS,
    EFFECT,
    EXTERNAL,
    INLINE,
    MERGE,
    MERGE_SOURCE,
    MUTATION,
    PROBE,
    QUERY,
    RELATION,
    SOURCE,
    UNSUPPORTED,
    WRITE,
)


def _query(sql: str) -> None:
    if MUTATION.search(sql) or EXTERNAL.search(sql):
        raise RefereeError("Expected a single read-only query")
    inline: re.Match[str] | None = INLINE.fullmatch(sql)
    if inline and not RELATION.search(inline[2]) and not RELATION.search(inline[3]):
        return
    if not QUERY.match(sql) or RELATION.search(sql):
        raise RefereeError("Expected an inline query")


def pending_case(path: Path) -> Row:
    """Reject unsupported setup or session state before contacting the warehouse."""
    case: Row = json.loads(path.read_text())
    if case["source_dialect"] != SOURCE or case["case_hash"] != path.stem:
        raise RefereeError(f"Expected a pending Databricks case: {path}")
    if (
        any(case.get(key) for key in UNSUPPORTED)
        or not row_of(case.get("pinned_parameters", {})).items() <= DEFAULTS.items()
    ):
        raise RefereeError(f"Unsupported case settings: {path}")
    setup: list[str] = texts_of(case.get("setup", []))
    if EFFECT not in case:
        if setup:
            raise RefereeError("Expected a self-contained query")
        _query(str(case["source_sql"]))
        return case
    _local_effect(setup=setup, effect=row_of(case[EFFECT]))
    return case


def _local_effect(*, setup: list[str], effect: Row) -> None:
    tables: set[str] = set()
    statements: list[str] = texts_of(effect["statements"])
    if not statements or not effect["probes"]:
        raise RefereeError("Expected statements and probes")
    for sql in setup + statements:
        match: re.Match[str] | None = WRITE.match(sql)
        if not match or EXTERNAL.search(sql):
            raise RefereeError("Expected local table setup or DML")
        table: str = match[3].lower()
        body: str = sql[match.end() :]
        if match[1].upper().startswith(MERGE):
            source: re.Match[str] | None = MERGE_SOURCE.match(body)
            if not source or source[2].lower() not in tables:
                raise RefereeError("Expected a case-local MERGE source")
            body = body[source.end() :]
        if RELATION.search(body):
            raise RefereeError("Unexpected relation in table setup or DML")
        if match[1].upper().startswith(CREATE):
            tables.add(table)
        elif table not in tables:
            raise RefereeError("Write target must be created by this case")
    for sql in texts_of(effect["probes"]):
        probe: re.Match[str] | None = PROBE.fullmatch(sql)
        if not probe or probe[2].lower() not in tables:
            raise RefereeError("Expected a case-local probe")

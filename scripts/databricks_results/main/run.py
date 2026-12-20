"""Record reviewed pending cases on one Databricks SQL warehouse."""

from __future__ import annotations

import argparse
import json
import os
import re
from pathlib import Path

from scripts.databricks_receipts._helpers.rows import data_array, row_of, texts_of
from scripts.databricks_receipts.classes.client import Client
from scripts.databricks_receipts.constants import EXPECTED_COLLATION
from scripts.databricks_receipts.exceptions import RefereeError
from scripts.databricks_receipts.types import Row
from scripts.databricks_results._helpers.record import journal_line
from scripts.databricks_results.constants import (
    CREATE,
    DEFAULTS,
    DEFAULTS_SQL,
    EFFECT,
    EXTERNAL,
    MUTATION,
    QUERY,
    RECORDER_HELP,
    REQUIRED,
    SETTINGS_SQL,
    SOURCE,
    UNSUPPORTED,
    UTC_ZONES,
    WRITE,
)


def _query(sql: str) -> None:
    if not QUERY.match(sql) or MUTATION.search(sql) or EXTERNAL.search(sql):
        raise RefereeError("Expected a single read-only query")


def _pending(path: Path) -> Row:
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
    effect: Row = row_of(case[EFFECT])
    tables: set[str] = set()
    statements: list[str] = texts_of(effect["statements"])
    if not statements or not effect["probes"]:
        raise RefereeError("Expected statements and probes")
    for sql in setup + statements:
        match: re.Match[str] | None = WRITE.match(sql)
        if not match or EXTERNAL.search(sql):
            raise RefereeError("Expected local table setup or DML")
        table: str = match[3].lower()
        if match[1].upper().startswith(CREATE):
            tables.add(table)
        elif table not in tables:
            raise RefereeError("Write target must be created by this case")
    for sql in texts_of(effect["probes"]):
        _query(sql)
    return case


def run_recorder(argv: list[str] | None = None) -> int:
    """Write each complete response once, keeping prior lines if a later case fails."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=RECORDER_HELP)
    parser.add_argument("--journal", required=True, type=Path)
    parser.add_argument("pending", type=Path, nargs="+")
    args: argparse.Namespace = parser.parse_args(argv)
    cases: list[Row] = [_pending(path) for path in args.pending]
    if len({case["case_hash"] for case in cases}) != len(cases):
        raise RefereeError("Duplicate pending case")
    client: Client = Client()
    with os.fdopen(
        os.open(args.journal, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "w"
    ) as journal:
        version, zone, collation = data_array(client.require(sql=DEFAULTS_SQL, schema=None))[0]
        settings: dict[str, str] = {
            row[0].upper(): row[1]
            for row in data_array(client.require(sql=SETTINGS_SQL, schema=None))
        }
        if (
            zone not in UTC_ZONES
            or collation != EXPECTED_COLLATION
            or not REQUIRED.items() <= settings.items()
        ):
            raise RefereeError("Expected UTC, UTF8_BINARY, ANSI mode and corrected time parsing")
        print(f"sqlbabel import-databricks --warehouse-version {version}", flush=True)
        for case in cases:
            print(json.dumps(journal_line(client=client, case=case)), file=journal, flush=True)
    return 0

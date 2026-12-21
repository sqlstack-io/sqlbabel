"""Record reviewed pending cases on one Databricks SQL warehouse."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path

from scripts.databricks_receipts._helpers.rows import data_array
from scripts.databricks_receipts.constants import EXPECTED_COLLATION
from scripts.databricks_receipts.exceptions import RefereeError
from scripts.databricks_receipts.types import Row
from scripts.databricks_results._helpers.record import journal_line
from scripts.databricks_results._helpers.scope import pending_case
from scripts.databricks_results.classes.client import JournalClient
from scripts.databricks_results.constants import (
    DEFAULTS_SQL,
    RECORDER_HELP,
    REQUIRED,
    UTC_ZONES,
)


def run_recorder(argv: list[str] | None = None) -> int:
    """Write each complete response once, keeping prior lines if a later case fails."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=RECORDER_HELP)
    parser.add_argument("--journal", required=True, type=Path)
    parser.add_argument("pending", type=Path, nargs="+")
    args: argparse.Namespace = parser.parse_args(argv)
    cases: list[Row] = [pending_case(path) for path in args.pending]
    if len({case["case_hash"] for case in cases}) != len(cases):
        raise RefereeError("Duplicate pending case")
    client: JournalClient = JournalClient()
    with os.fdopen(
        os.open(args.journal, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "w"
    ) as journal:
        version, zone, collation = data_array(client.require(sql=DEFAULTS_SQL, schema=None))[0]
        settings: dict[str, str] = {}
        for key in REQUIRED:
            for row in data_array(client.require(sql=f"SET {key}", schema=None)):
                settings[row[0].upper()] = row[1]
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

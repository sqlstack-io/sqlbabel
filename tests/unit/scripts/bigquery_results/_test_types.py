"""Test types for the BigQuery result recorder."""

from __future__ import annotations

from dataclasses import dataclass

from scripts.bigquery_receipts.types import Row


@dataclass(frozen=True)
class RecordTestCase:
    description: str
    sql: str
    dry_errors: list[Row]
    job_errors: list[Row]
    expected_state: str
    expected_isolated: bool


@dataclass(frozen=True)
class StopTestCase:
    description: str
    dry_errors: list[Row]
    billed: int
    expected_match: str

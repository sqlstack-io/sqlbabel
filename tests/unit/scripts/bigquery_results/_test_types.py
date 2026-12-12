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
    expected_message: str


@dataclass(frozen=True)
class StopTestCase:
    description: str
    sql: str
    dry_errors: list[Row]
    job_errors: list[Row]
    billed: int
    cached: bool
    results_status: int
    expected_match: str


@dataclass(frozen=True)
class SkipTestCase:
    description: str
    sql: str
    expected_match: str


@dataclass(frozen=True)
class ScratchTestCase:
    description: str
    schemas: list[str]
    failing_drops: tuple[str, ...]
    expected_dropped: list[str]
    expected_match: str


@dataclass(frozen=True)
class ResumeTestCase:
    description: str
    journal: list[Row]
    expected_pending: list[str]


@dataclass(frozen=True)
class JournalTestCase:
    description: str
    text: str
    expected_match: str

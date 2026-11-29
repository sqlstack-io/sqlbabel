"""Test types for the ClickHouse referee."""

from __future__ import annotations

from dataclasses import dataclass

from scripts.clickhouse_receipts.models import Logged, Reply


@dataclass(frozen=True)
class PhaseTestCase:
    description: str
    probe: Reply
    execution: Reply
    logged: Logged | None
    expected_phase: str
    expected_code: str | None
    expected_parse_only: str | None


@dataclass(frozen=True)
class UndecidedTestCase:
    description: str
    probe: Reply
    execution: Reply
    logged: Logged | None
    expected_reason: str


@dataclass(frozen=True)
class StatementEndTestCase:
    description: str
    text: str
    message: str
    expected_end: int | None


@dataclass(frozen=True)
class PublishTestCase:
    description: str
    message: str
    expected: str

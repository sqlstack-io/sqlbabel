"""Test types for the ClickHouse referee."""

from __future__ import annotations

from dataclasses import dataclass

from scripts.clickhouse_receipts.models import Logged, Observation, Reply
from scripts.clickhouse_receipts.types import Row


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
    expected_published: str


@dataclass(frozen=True)
class StreamedExceptionTestCase:
    description: str
    tag: str | None
    tail: str
    expected_message: str | None


@dataclass(frozen=True)
class EscapedTestCase:
    description: str
    text: str
    expected_escaped: str


@dataclass(frozen=True)
class ReceiptTestCase:
    description: str
    observation: Observation
    expected_outcome: str
    expected_engine_code: str | None
    expected_parse_only: str | None


@dataclass(frozen=True)
class CloudSplitTestCase:
    description: str
    cloud_toml: str
    cases: tuple[Row, ...]
    expected_kept: tuple[str, ...]
    expected_skipped: tuple[str, ...]


@dataclass(frozen=True)
class CompareTestCase:
    description: str
    second_phase: str
    expected_exit: int
    expected_line: str


@dataclass(frozen=True)
class SessionTestCase:
    description: str
    session: dict[str, str]
    expected_refusal: str | None

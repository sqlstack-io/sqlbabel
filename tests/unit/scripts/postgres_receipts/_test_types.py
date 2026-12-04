"""Test types for the PostgreSQL referee."""

from __future__ import annotations

from dataclasses import dataclass

from scripts.postgres_receipts.models import Failure


@dataclass(frozen=True)
class ParserCheckTestCase:
    description: str
    sql: str
    expected_check: str


@dataclass(frozen=True)
class PhaseTestCase:
    description: str
    refusal: Failure | None
    failure: Failure | None
    expected_phase: str
    expected_basis: str
    expected_engine_code: str | None
    expected_parse_only: str | None
    raw_parser: str | None = None
    expected_raw_parser: str | None = None


@dataclass(frozen=True)
class CheckTextTestCase:
    description: str
    check: str
    sql: str
    expected_text: str

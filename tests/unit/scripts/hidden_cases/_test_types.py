"""Test types for hidden cases."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any

from scripts.hidden_cases.models import Recorded, Sealed


@dataclass(frozen=True)
class StandingTestCase:
    description: str
    record: tuple[Recorded, ...]
    expected_standing: str


@dataclass(frozen=True)
class RenewalTestCase:
    description: str
    sql: str
    answer: str
    expected_outcome: str


@dataclass(frozen=True)
class FirstRunTestCase:
    description: str
    digest: str
    source: str
    expected_reason: str


@dataclass(frozen=True)
class UnprovenTestCase:
    description: str
    tree: dict[str, Any] | None
    answers: dict[str, str]
    expected_outcome: str


@dataclass(frozen=True)
class ListRowsTestCase:
    description: str
    warehouse: str
    expected_null_inside: bool


@dataclass(frozen=True)
class EmptyTestCase:
    description: str
    sealed: Sealed
    expected_reason: str

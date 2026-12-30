"""Test types for hidden cases."""

from __future__ import annotations

from dataclasses import dataclass

from scripts.hidden_cases.models import Recorded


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

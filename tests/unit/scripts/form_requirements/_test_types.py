"""Test types for the required values."""

from __future__ import annotations

from dataclasses import dataclass

from scripts.form_requirements.models import DecimalType, NestedDivide


@dataclass(frozen=True)
class DivideCasesTestCase:
    description: str
    dividend: DecimalType
    divisor: DecimalType
    result: DecimalType | None
    expected_count: int
    expected_pairs: tuple[tuple[str, str | None, str | None], ...]


@dataclass(frozen=True)
class InnerRoundingTestCase:
    description: str
    nested: NestedDivide
    expected_pairs: tuple[tuple[str, str], ...]


@dataclass(frozen=True)
class StepPairsTestCase:
    description: str
    left: DecimalType
    right: DecimalType
    result: DecimalType
    expected_pairs: set[tuple[int, int]]

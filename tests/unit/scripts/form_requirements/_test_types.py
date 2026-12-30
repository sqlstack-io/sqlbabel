"""Test types for the required values."""

from __future__ import annotations

from dataclasses import dataclass

from scripts.form_requirements.models import DecimalType


@dataclass(frozen=True)
class DivideCasesTestCase:
    description: str
    dividend: DecimalType
    divisor: DecimalType
    decimals: int | None
    expected_count: int
    expected_pairs: tuple[tuple[str, str | None, str | None], ...]

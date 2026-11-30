"""Test types for the ClickHouse obligation build."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class CaseTestCase:
    description: str
    family: str
    form: str
    expected_present: tuple[tuple[str, str], ...]
    expected_absent_prefix: str

"""Test types for the PostgreSQL translation obligations build."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class SignedGroupTestCase:
    description: str
    group: str
    expected_cases: tuple[str, ...]

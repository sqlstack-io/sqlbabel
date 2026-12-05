"""Test types for the SQLite translation obligation builder."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class RetainedCategoryTestCase:
    description: str
    category: str
    expected_references: list[str]

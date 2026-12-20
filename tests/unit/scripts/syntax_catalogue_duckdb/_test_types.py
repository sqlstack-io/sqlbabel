"""Test types for the DuckDB omission audit's review and the engine extract."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class UnseenTestCase:
    description: str
    removed_rows: frozenset[str]
    unwalked_rules: frozenset[str]
    expected_problems: list[str]


@dataclass(frozen=True)
class EngineExtractTestCase:
    description: str
    extract: str
    expected_width: int

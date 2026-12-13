"""Test types for the Databricks translation obligation build."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class BuildTestCase:
    description: str
    edit: str
    expected_code: int
    expected_cited: tuple[tuple[str, ...], ...]


@dataclass(frozen=True)
class GrammarTestCase:
    description: str
    digest: str
    expected_code: int
    expected_rows: tuple[tuple[object, ...], ...]


@dataclass(frozen=True)
class DeclaredTestCase:
    description: str
    other: tuple[str, str]
    failure: str
    digest: str
    expected_cases: tuple[str, ...]
    expected_reason: bool
    other_outcome: str | None = None


@dataclass(frozen=True)
class StableIdTestCase:
    description: str
    retired: tuple[str, ...]
    null_tags: str
    expected_rows: tuple[tuple[str, tuple[str, ...]], ...]


@dataclass(frozen=True)
class LoudIdTestCase:
    description: str
    early_type: str
    expected_rows: tuple[tuple[str, str, tuple[str, ...]], ...]


@dataclass(frozen=True)
class UnfittedTestCase:
    description: str
    unfitted: tuple[str, ...]
    expected_rows: tuple[tuple[str, tuple[str, ...]], ...]


@dataclass(frozen=True)
class RowsCitationTestCase:
    description: str
    outcome: str
    expected_rows: tuple[tuple[str, tuple[str, ...]], ...]

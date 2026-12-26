"""Test types for the translation efficiency metrics."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class MetricsTestCase:
    description: str
    head_candidates: tuple[str, ...]
    head_matchers: tuple[str, ...]
    deleted: tuple[str, ...]
    expected_exit: int
    expected_lines: tuple[str, ...]


@dataclass(frozen=True)
class UnreadableBaseTestCase:
    description: str
    base: str
    expected_exit: int

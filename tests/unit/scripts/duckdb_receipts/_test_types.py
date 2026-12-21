"""Test types for the DuckDB referee's engine check."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class EngineDigestTestCase:
    description: str
    expected_pattern: str

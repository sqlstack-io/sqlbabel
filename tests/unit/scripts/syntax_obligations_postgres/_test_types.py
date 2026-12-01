"""Test types for the PostgreSQL obligation build's typed fills."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class TypedFillTestCase:
    description: str
    grammar: str
    expected_fills: dict[str, str]

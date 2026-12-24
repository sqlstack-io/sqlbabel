"""Test types for step proof runs."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class NormalizedTestCase:
    description: str
    text: str
    expected_text: str

"""Test types for the stable obligation ids."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class StableIdTestCase:
    description: str
    dialect: str
    retired: tuple[str, ...]
    null_tags: str
    expected_rows: tuple[tuple[str, tuple[str, ...]], ...]

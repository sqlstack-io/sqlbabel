"""Test types for the form list check."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class FormListTestCase:
    description: str
    path: str
    old: str
    new: str
    expected_exit: int
    expected_fragment: str

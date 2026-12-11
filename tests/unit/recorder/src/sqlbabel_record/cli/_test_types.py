"""Test types for the `sqlbabel-record` command."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class CommandTestCase:
    description: str
    pending_text: str
    arguments: tuple[str, ...]
    expected_status: int
    expected_message: str

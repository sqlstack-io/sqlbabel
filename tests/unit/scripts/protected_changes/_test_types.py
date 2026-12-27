"""Test types for protected change detection."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class PatternTestCase:
    description: str
    patterns: tuple[str, ...]
    expected_match: bool


@dataclass(frozen=True)
class ProtectedTestCase:
    description: str
    changed: tuple[str, ...]
    expected_paths: tuple[str, ...]


@dataclass(frozen=True)
class ApprovalTestCase:
    description: str
    comments: tuple[str, ...]
    expected_approved: bool


@dataclass(frozen=True)
class GateTestCase:
    description: str
    changed: tuple[str, ...]
    comments: tuple[str, ...]
    expected_exit: int

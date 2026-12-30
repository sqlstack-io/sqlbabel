"""Test types for the tree wall check."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class WallTestCase:
    description: str
    path: str
    old: str
    new: str
    expected_fragment: str


@dataclass(frozen=True)
class SourceTestCase:
    description: str
    crate: str
    source: str
    expected_fragment: str


@dataclass(frozen=True)
class OpenSourceTestCase:
    description: str
    crate: str
    source: str
    expected_exit: int


@dataclass(frozen=True)
class FileTestCase:
    description: str
    removed: tuple[str, ...]
    linked: tuple[str, ...]
    expected_fragment: str

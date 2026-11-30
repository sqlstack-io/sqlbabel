"""Test types for the ClickHouse catalogue and its omission audit."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class NotationTestCase:
    description: str
    written: str
    statement: bool
    expected_notation: str


@dataclass(frozen=True)
class UnreadTestCase:
    description: str
    written: str
    call_block: bool
    expected_unread: bool


@dataclass(frozen=True)
class BadgeTestCase:
    description: str
    markdown: str
    expected_cloud: list[bool]
    expected_page_cloud: bool


@dataclass(frozen=True)
class ReadsTestCase:
    description: str
    line: str
    text: str
    expected_written: bool


@dataclass(frozen=True)
class FenceTestCase:
    description: str
    markdown: str
    expected_blocks: list[tuple[tuple[str, ...], str]]


@dataclass(frozen=True)
class HashTestCase:
    description: str
    pinned: str
    current: str
    expected_problems: list[str]


@dataclass(frozen=True)
class RootFileTestCase:
    description: str
    file: str
    expected_table: str


@dataclass(frozen=True)
class HandFileTestCase:
    description: str
    file: str
    expected_every_table: bool


@dataclass(frozen=True)
class ReviewTestCase:
    description: str
    missing: tuple[str, ...]
    rows: tuple[tuple[str, str], ...]
    expected_problems: list[str]

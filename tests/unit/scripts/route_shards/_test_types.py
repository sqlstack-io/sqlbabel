"""Test types for route shards."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class JoinTestCase:
    description: str
    extra_observations: dict[str, object]
    expected_reads: tuple[tuple[object, object], ...]


@dataclass(frozen=True)
class LoadTestCase:
    description: str
    tamper: Callable[[Path], object]
    expected_error: str


@dataclass(frozen=True)
class CheckTestCase:
    description: str
    change: Callable[[Path], object]
    expected_exit: int


@dataclass(frozen=True)
class AppendTestCase:
    description: str
    rows: tuple[object, object]
    expected_records: int


@dataclass(frozen=True)
class ControlTestCase:
    description: str
    shard: bytes
    expected_results: list[str]

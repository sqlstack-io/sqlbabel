"""Test cases for registering project Python functions."""

from __future__ import annotations

from collections.abc import Callable, Mapping
from dataclasses import dataclass
from typing import Any


@dataclass(frozen=True)
class CallTestCase:
    description: str
    function: Mapping[str, Any]
    handler: Callable[..., Any]
    sql: str
    expected_value: Any


@dataclass(frozen=True)
class CrossingTestCase:
    description: str
    function: Mapping[str, Any]
    handler: Callable[..., Any]
    sql: str
    expected_message: str


@dataclass(frozen=True)
class VolatilityTestCase:
    description: str
    volatility: str
    expected_side_effects: bool


@dataclass(frozen=True)
class RegistrationTestCase:
    description: str
    abi: str
    duckdb_version: str
    handler_names: tuple[str, ...]
    expected_message: str


@dataclass(frozen=True)
class QualifiedCallTestCase:
    description: str
    sql: str
    session: Mapping[str, str]
    bind_check: bool
    expected_rows: tuple[tuple[Any, ...], ...]


@dataclass(frozen=True)
class QualifiedRefusalTestCase:
    description: str
    sql: str
    expected_refusal: str


@dataclass(frozen=True)
class RuntimeExtraTestCase:
    description: str
    extra: str
    expected_requirements: tuple[str, ...]


@dataclass(frozen=True)
class PartitionTestCase:
    description: str
    lines: str
    expected_keys: list[str | None]
    call: str | None = None


@dataclass(frozen=True)
class TableErrorTestCase:
    description: str
    expected_cause: type[Exception]
    expected_columns: str

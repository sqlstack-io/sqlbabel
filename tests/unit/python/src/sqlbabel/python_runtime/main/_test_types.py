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

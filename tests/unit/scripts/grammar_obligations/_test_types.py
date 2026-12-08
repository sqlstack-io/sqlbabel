"""Test types for the syntax obligation generator."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any

from scripts.grammar_obligations.types import Row


@dataclass(frozen=True)
class ShortenedTargetTestCase:
    description: str
    grammar: str
    expected_last_tokens: frozenset[str]


@dataclass(frozen=True)
class SetupBindingTestCase:
    description: str
    receipt_sql_sha256: str
    report_input_sql_sha256: str
    expected_setup: tuple[str, ...]


@dataclass(frozen=True)
class DisputedFormMarkTestCase:
    description: str
    sql: str
    expected_mark: str
    expected_expect: str


@dataclass(frozen=True)
class DisprovedExpectationTestCase:
    description: str
    sql: str
    settlement: str
    phase: str
    expected_expect: str
    expected_mark: str | None


@dataclass(frozen=True)
class ProbeSettlementTestCase:
    description: str
    receipts: tuple[Row, ...]
    expected_expect: str
    expected_mark: str | None


@dataclass(frozen=True)
class PackedRefusalTestCase:
    description: str
    refused_sql: str
    phase: str
    expected_option_sql: tuple[str, ...]


@dataclass(frozen=True)
class RenderedCaseTestCase:
    description: str
    catalogue: str
    unpacked: frozenset[str]
    sql: str
    expected_expect: str
    expected_note: str


@dataclass(frozen=True)
class DefinitionAlternativeTestCase:
    description: str
    catalogue: str
    expected_sql: dict[str, str]
    limits: str = ""


@dataclass(frozen=True)
class InteractionPairTestCase:
    description: str
    pair: tuple[str, str]
    expected_pair: list[str]


@dataclass(frozen=True)
class RefusedPairTestCase:
    description: str
    pair: tuple[str, str]
    expected_message: str


@dataclass(frozen=True)
class ClauseTestCase:
    description: str
    kind: str
    target: str
    expected_sql: tuple[str, ...]


@dataclass(frozen=True)
class CheckedBuildersTestCase:
    description: str
    expected_routes: dict[str, tuple[bool, bool]]


@dataclass(frozen=True)
class OneProcessTestCase:
    description: str
    dialect: str
    expected_outcomes: list[str]


@dataclass(frozen=True)
class SharedWriteTestCase:
    description: str
    source: str
    expected_writes: list[str]


@dataclass(frozen=True)
class FrozenTableTestCase:
    description: str
    table: Any
    key: Any
    expected_error: str = "'mappingproxy' object does not support item assignment"


@dataclass(frozen=True)
class SharedWriteTreeTestCase:
    description: str
    directory: str
    expected_writes: dict[str, list[str]]


@dataclass(frozen=True)
class DistinctListTestCase:
    description: str
    grammar: str
    expected_sql: list[str]
    fills: dict[str, str] = field(default_factory=dict)
    references: dict[str, frozenset[str]] = field(default_factory=dict)


@dataclass(frozen=True)
class RepeatedItemTestCase:
    description: str
    form: str
    catalogue: str
    fills: dict[str, str]
    expected_message: str


@dataclass(frozen=True)
class NamesFormTestCase:
    description: str
    key: str
    form: str
    expected_named: bool


@dataclass(frozen=True)
class MarkerProblemTestCase:
    description: str
    keys: tuple[str, ...]
    expected_problems: list[str]


@dataclass(frozen=True)
class DialectMarkerTestCase:
    description: str
    constants: str
    root: str
    prefix: str
    expected_problems: list[str] = field(default_factory=list)


@dataclass(frozen=True)
class UnreviewedMarkerTestCase:
    description: str
    expected_count: int

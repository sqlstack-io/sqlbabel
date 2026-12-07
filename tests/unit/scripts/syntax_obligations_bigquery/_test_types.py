"""Test types for the BigQuery obligation build's tombstone guard."""

from __future__ import annotations

from dataclasses import dataclass, field


@dataclass(frozen=True)
class TombstoneTestCase:
    description: str
    limits: str
    retired: str
    expected_error: str
    expected_present: bool


@dataclass(frozen=True)
class GateTestCase:
    description: str
    expect: str
    stage: str
    parsed: bool
    message: str
    expected_disagreements: int
    expected_unmapped: list[str]
    receipt_phase: str = ""


@dataclass(frozen=True)
class TokensTestCase:
    description: str
    sql: str
    expected_sql: str


@dataclass(frozen=True)
class WithdrawalTestCase:
    description: str
    sql: str
    parsed: bool
    expected_error: str


@dataclass(frozen=True)
class SettleTestCase:
    description: str
    parsed: bool
    settle: frozenset[str]
    expected_expect: str
    message: str = "m"


@dataclass(frozen=True)
class ShapeTestCase:
    description: str
    parsed: bool
    message: str
    expected_error: str


@dataclass(frozen=True)
class ClassTestCase:
    description: str
    form: str
    grammar: str
    placeholder: str
    expected_class: str


@dataclass(frozen=True)
class OperandFillTestCase:
    description: str
    form: str
    expected_fills: dict[str, str]


@dataclass(frozen=True)
class SignatureFillTestCase:
    description: str
    form: str
    family: str
    expected_fills: dict[str, str]
    expected_clauses: dict[str, str] = field(default_factory=dict)


@dataclass(frozen=True)
class NoOverTestCase:
    description: str
    form: str
    grammar: list[str]
    expected_sql: list[list[str]]


@dataclass(frozen=True)
class CheckTestCase:
    description: str
    relative: str
    old: str
    new: str
    expected_code: int
    expected_stale: int


@dataclass(frozen=True)
class RepeatedSettingTestCase:
    description: str
    sql: str
    expected_fields: list[str]


@dataclass(frozen=True)
class SettingListTestCase:
    description: str
    form: str
    grammar: list[str]
    expected_repeated: list[str]


@dataclass(frozen=True)
class UnknownFillTestCase:
    description: str
    dropped_form_fills: str
    cased_keyword: str
    expected_found: list[str]


@dataclass(frozen=True)
class UnknownFillRefusalTestCase:
    description: str
    dropped_form_fills: str
    expected_error: str


@dataclass(frozen=True)
class GraphCaseTestCase:
    description: str
    fault: str
    expected_faulty: list[str]


@dataclass(frozen=True)
class ScriptedTestCase:
    description: str
    sql: str
    expected_sql: str

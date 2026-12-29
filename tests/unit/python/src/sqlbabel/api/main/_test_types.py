"""Test cases for the sqlbabel Python API."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any

from sqlbabel import ConvertOptions, Span


@dataclass(frozen=True)
class DuckdbFixtureTestCase:
    description: str
    subquery: str
    expected_projection: str


@dataclass(frozen=True)
class DuckdbGuardTestCase:
    description: str
    query: str
    message: str
    expected_sql: str


@dataclass(frozen=True)
class DuckdbJoinTestCase:
    description: str
    target: str
    expected_operator: str
    expected_week: str


@dataclass(frozen=True)
class DuckdbPercentileTestCase:
    description: str
    fraction: str
    values: str
    expected_value: str
    precision: int = 12


@dataclass(frozen=True)
class DuckdbScaleTestCase:
    description: str
    scale: int
    expected_converted: bool


@dataclass(frozen=True)
class DuckdbSourceTestCase:
    description: str
    target: str
    expected_wide: str
    expected_limit: str
    expected_label: str
    expected_warning: bool
    quote: str = "`"
    expected_mapping_errors: tuple[str, ...] = ()


@dataclass(frozen=True)
class AverageTestCase:
    description: str
    tail: str
    expected_rows: list[tuple[object, ...]]


@dataclass(frozen=True)
class CheckTestCase:
    description: str
    sql: str
    expected_ok: bool
    expected_codes: tuple[str, ...]
    expected_positions: tuple[tuple[int, int], ...]


@dataclass(frozen=True)
class RenderTestCase:
    description: str
    sql: str
    path: str
    expected_rendered: str
    expected_help: str | None


@dataclass(frozen=True)
class CallDepthTestCase:
    description: str
    levels: int
    max_call_depth: int | None
    expected_codes: tuple[str, ...]
    expected_helps: tuple[str, ...]
    expected_labels: tuple[str, ...]


@dataclass(frozen=True)
class CallDepthRefusalTestCase:
    description: str
    max_call_depth: int
    expected_message: str


@dataclass(frozen=True)
class FailureTestCase:
    description: str
    sql: str
    options: ConvertOptions | None
    expected_message: str


@dataclass(frozen=True)
class CommandLineTestCase:
    description: str
    sql: str
    arguments: tuple[str, ...]
    options: ConvertOptions
    expected_converted: bool


@dataclass(frozen=True)
class BoundSqliteTestCase:
    description: str
    #: Each SQLite statement of the script, with the values sqlite3 binds to it.
    statements: tuple[tuple[str, tuple[Any, ...] | dict[str, Any]], ...]
    bindings: dict[str, str]
    #: The rows the last statement returns, as SQLite returns them.
    expected_rows: list[tuple[Any, ...]]


@dataclass(frozen=True)
class TypedDiagnosticTestCase:
    description: str
    sql: str
    options: ConvertOptions
    expected_identity: tuple[str, str, str]
    expected_span: Span


@dataclass(frozen=True)
class DeepChainTestCase:
    description: str
    sql: str
    expected_converted: bool
    expected_codes: tuple[str, ...]


@dataclass(frozen=True)
class ProjectTestCase:
    description: str
    session: dict[str, str]
    arguments: tuple[str, ...]
    expected_notes: int


@dataclass(frozen=True)
class JoinKeyTestCase:
    description: str
    condition: str
    expected_rows: list[tuple[object, ...]]


@dataclass(frozen=True)
class JoinRaiseTestCase:
    description: str
    sql: str
    tables: str
    expected_error: str


@dataclass(frozen=True)
class JoinGuardTestCase:
    description: str
    sql: str
    tables: str
    expected_rows: list[tuple[object, ...]]


@dataclass(frozen=True)
class BindCheckTestCase:
    description: str
    sql: str
    expected_converted: bool


@dataclass(frozen=True)
class ClickHouseRefusalTestCase:
    description: str
    sql: str
    expected_construct: str
    expected_code: str


@dataclass(frozen=True)
class MembershipTestCase:
    description: str
    sql: str
    expected_rows: tuple[tuple[object, ...], ...]
    allow: dict[str, bool] = field(default_factory=dict)
    differences: tuple[str, ...] = ()


@dataclass(frozen=True)
class MembershipRefusalTestCase:
    description: str
    sql: str
    expected_refusal: str
    allow: dict[str, bool] = field(default_factory=dict)


@dataclass(frozen=True)
class AllowTestCase:
    description: str
    options: ConvertOptions
    expected_converted: bool
    expected_help: str | None
    expected_allowed_by: str | None


@dataclass(frozen=True)
class ConfiguredAllowTestCase:
    description: str
    config_text: str
    options: ConvertOptions
    expected_helps: tuple[str, ...]


@dataclass(frozen=True)
class VariantTestCase:
    description: str
    sql: str
    expected_rows: list[tuple[object, ...]]
    difference: str = ""
    guard: str = ""


@dataclass(frozen=True)
class FunctionRunTestCase:
    description: str
    functions: tuple[tuple[str, dict[str, Any], str], ...]
    query: str
    expected_rows: list[tuple[object, ...]]


@dataclass(frozen=True)
class FunctionRefusalTestCase:
    description: str
    signature: dict[str, Any]
    body: str
    expected_code: str
    expected_label: str


@dataclass(frozen=True)
class FunctionOverrideTestCase:
    description: str
    bind_check: bool
    expected_rows: list[tuple[object, ...]]


@dataclass(frozen=True)
class FunctionErrorTestCase:
    description: str
    name: str
    options: ConvertOptions
    expected_message: str


@dataclass(frozen=True)
class FunctionCommandTestCase:
    description: str
    header: str
    body: str
    expected_divergences: dict[str, tuple[str, ...]]

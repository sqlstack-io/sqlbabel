"""Statement API recording scenarios."""

from dataclasses import dataclass


@dataclass(frozen=True)
class RecordTestCase:
    description: str
    kind: str
    truncated: bool
    expected_error: str | None
    expected_rows: list[list[None]] | None = None


@dataclass(frozen=True)
class EffectTestCase:
    description: str
    expected: dict[str, object]
    expected_state: str
    sql: str = "DELETE FROM items WHERE x = 2"
    count_column: bool = False


@dataclass(frozen=True)
class ScopeTestCase:
    description: str
    sql: str
    expected_error: str
    probe: str = "SELECT * FROM items"

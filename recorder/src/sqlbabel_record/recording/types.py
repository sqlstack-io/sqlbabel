"""Session parameter values and the warehouse session the recorder drives."""

from __future__ import annotations

from collections.abc import Callable, Sequence
from typing import Protocol

from sqlbabel_record.recording.models import StatementResult, WarehouseFailure

type SessionValue = bool | int | str
type SessionParameters = tuple[tuple[str, SessionValue], ...]


class SubMicrosecondCheck(Protocol):
    """Counts, per 0-based result column position, a query's values with sub-microsecond digits."""

    def __call__(self, *, query_id: str, positions: Sequence[int]) -> tuple[int, ...]:
        """The counts, in `positions` order; raises `UnrecordableResultError` on any doubt."""
        ...


class WarehouseSession(Protocol):
    """A warehouse connection with fixed session parameters."""

    def warehouse_version(self) -> str:
        """The warehouse version."""
        ...

    def connector(self) -> str:
        """The client name and version."""
        ...

    def run_batch(self, statements: Sequence[str]) -> list[StatementResult] | None:
        """Run statements in one request; `None` asks for a rerun one statement at a time."""
        ...

    def run_one(
        self, *, statement: str, expected_error: bool = False, unset_variable: str | None = None
    ) -> StatementResult:
        """Run one statement; a recordable SQL error or an unrecordable result is the result."""
        ...

    def compile_failure(self, statement: str) -> WarehouseFailure | None:
        """Compile a statement without running it or creating anything; absent when it compiles."""
        ...

    def execute(self, statement: str) -> int | None:
        """Run setup or a mutation, returning its DML count when available; errors raise."""
        ...

    def current_schema(self) -> str | None:
        """`CURRENT_SCHEMA()`, absent when none is in use."""
        ...

    def session_parameters(self) -> dict[str, str]:
        """Every parameter's value as `SHOW PARAMETERS IN SESSION` reports it, by name."""
        ...

    def close(self) -> None:
        """Close the connection."""
        ...


type SessionFactory = Callable[[SessionParameters], WarehouseSession]

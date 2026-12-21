"""A Snowflake connection driven by the recorder."""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import replace
from decimal import Decimal
from functools import partial
from importlib.metadata import version
from typing import Any

import pyarrow as pa
from snowflake.connector.errors import NotSupportedError, ProgrammingError

from sqlbabel_record.recording.constants import (
    COUNTED_DML,
    EXACT_CALL_TYPES,
    EXPLAIN_PREFIX,
    FLOW_OPERATOR,
    IMMEDIATE,
    MERGE,
    MERGE_COUNTS,
    MISSING_VARIABLE_ERROR,
    PARAMETER_KEY_COLUMN,
    PARAMETER_VALUE_COLUMN,
    QUERY_ID_CHARACTERS,
    REQUIRED_MERGE_COUNTS,
    SESSION_DEPENDENT_SQLSTATES,
    SESSION_FAILURE_SQLSTATE_CLASSES,
    SHOW_SESSION_PARAMETERS,
)
from sqlbabel_record.recording.exceptions import RecorderError, UnrecordableResultError
from sqlbabel_record.recording.models import ColumnDescription, StatementResult, WarehouseFailure
from sqlbabel_record.referee.constants import (
    BUILTIN_COLUMN,
    BUILTIN_VALUE,
    IDENTITY_FUNCTIONS,
    SHOW_FUNCTIONS,
)
from sqlbabel_record.snowflake._helpers.cursors import (
    compile_message,
    describe_column,
    error_message,
    fetch,
    fetch_exact,
    require_batch_recordable,
    require_recordable,
    sub_microsecond_counts,
)


class SnowflakeSession:
    """Runs case SQL and returns the connector's Arrow results untouched."""

    def __init__(self, connection: Any) -> None:
        """Wrap an open connection."""
        self._connection: Any = connection

    def warehouse_version(self) -> str:
        """`CURRENT_VERSION()`."""
        return str(self._scalar("SELECT CURRENT_VERSION()"))

    def connector(self) -> str:
        """The installed connector name and version."""
        return f"snowflake-connector-python {version('snowflake-connector-python')}"

    def current_warehouse(self) -> str | None:
        """`CURRENT_WAREHOUSE()`, absent when none is in use."""
        value: object = self._scalar("SELECT CURRENT_WAREHOUSE()")
        return None if value is None else str(value)

    def run_batch(self, statements: Sequence[str]) -> list[StatementResult] | None:
        """Run statements as one request; `None` asks for a rerun one statement at a time."""
        if any(statement.upper().startswith(IMMEDIATE) for statement in statements):
            return None
        cursor: Any = self._connection.cursor()
        try:
            cursor.execute(";\n".join(statements), num_statements=len(statements))
            results: list[StatementResult] = [fetch(cursor)]
            for _ in statements[1:]:
                if not cursor.nextset():
                    raise RecorderError("the warehouse returned fewer results than statements")
                results.append(fetch(cursor))
        except ProgrammingError as error:
            require_batch_recordable(error)
            return None
        except UnrecordableResultError:
            return None
        finally:
            cursor.close()
        return results

    def run_one(
        self, *, statement: str, expected_error: bool = False, unset_variable: str | None = None
    ) -> StatementResult:
        """Run one statement; a recordable SQL error becomes the result."""
        cursor: Any = self._connection.cursor()
        try:
            cursor.execute(statement)
            return fetch_exact(
                cursor=cursor, exact=partial(sub_microsecond_counts, connection=self._connection)
            )
        except UnrecordableResultError as error:
            if isinstance(error.__cause__, NotSupportedError) and (
                FLOW_OPERATOR in statement
                or statement.lstrip().upper().startswith(("CALL ", IMMEDIATE))
            ):
                return self._call_result(query_id=cursor.sfqid, rows=cursor.fetchall())
            return StatementResult(
                query_id=cursor.sfqid, columns=(), table=None, failure=None, refusal=str(error)
            )
        except ProgrammingError as error:
            if not (
                unset_variable
                and error.errno == MISSING_VARIABLE_ERROR
                and error.sqlstate
                and error.sqlstate not in SESSION_DEPENDENT_SQLSTATES
                and error.sqlstate[:2] not in SESSION_FAILURE_SQLSTATE_CLASSES
                and f"Session variable '${unset_variable}' does not exist" in str(error.msg)
            ):
                require_recordable(error=error, expected_error=expected_error)
            return StatementResult(
                query_id=error.sfqid,
                columns=(),
                table=None,
                failure=WarehouseFailure(
                    errno=error.errno, sqlstate=error.sqlstate, message=error_message(error)
                ),
            )
        finally:
            cursor.close()

    def _call_result(self, *, query_id: str, rows: list[tuple[Any, ...]]) -> StatementResult:
        """Read a JSON-only CALL once as Arrow, keeping the original statement's identity."""
        if not query_id or not set(query_id) <= QUERY_ID_CHARACTERS:
            raise RecorderError("cannot read the CALL result without a valid query ID")
        cursor: Any = self._connection.cursor()
        try:
            cursor.execute(f"SELECT * FROM TABLE(RESULT_SCAN('{query_id}'))")
            result: StatementResult = fetch_exact(
                cursor=cursor, exact=partial(sub_microsecond_counts, connection=self._connection)
            )
            table: pa.Table | None = result.table
            if table is None or table.num_rows != len(rows):
                raise RecorderError("CALL result row count changed")
            if len(rows) <= 1:
                return replace(result, query_id=query_id)
            if any(column.type_name not in EXACT_CALL_TYPES for column in result.columns):
                raise RecorderError("cannot establish exact CALL row order")
            positions: dict[tuple[Any, ...], list[int]] = {}
            for index, row in enumerate(zip(*(c.to_pylist() for c in table.columns), strict=True)):
                positions.setdefault(row, []).append(index)
            order: list[int] = []
            for original in rows:
                if any(
                    type(v) not in (int, Decimal, str, bool, type(None)) for v in original
                ) or not positions.get(original):
                    raise RecorderError("CALL result does not match the original rows")
                order.append(positions[original].pop())
            return replace(result, query_id=query_id, table=table.take(order))
        except (ProgrammingError, UnrecordableResultError) as error:
            raise RecorderError("could not read the CALL result exactly") from error
        finally:
            cursor.close()

    def compile_failure(self, statement: str) -> WarehouseFailure | None:
        """Compile without executing. EXPLAIN cannot resolve $1 in metadata pipes."""
        if statement.startswith(("SHOW ", "DESC ", "LIST @")) and FLOW_OPERATOR in statement:
            described: tuple[ColumnDescription, ...] | WarehouseFailure = self.describe(statement)
            return described if isinstance(described, WarehouseFailure) else None
        cursor: Any = self._connection.cursor()
        try:
            cursor.execute(f"{EXPLAIN_PREFIX}{statement}")
        except ProgrammingError as error:
            return WarehouseFailure(
                errno=error.errno, sqlstate=error.sqlstate, message=compile_message(error)
            )
        finally:
            cursor.close()
        return None

    def describe(self, statement: str) -> tuple[ColumnDescription, ...] | WarehouseFailure:
        """The statement's result columns, which the connector describes without running it."""
        cursor: Any = self._connection.cursor()
        try:
            described: Any = cursor.describe(statement)
        except ProgrammingError as error:
            return WarehouseFailure(
                errno=error.errno, sqlstate=error.sqlstate, message=compile_message(error)
            )
        finally:
            cursor.close()
        return tuple(describe_column(column) for column in described or ())

    def builtin_functions(self) -> list[dict[str, str]]:
        """`SHOW FUNCTIONS` rows of built-in functions only, every value as text."""
        cursor: Any = self._connection.cursor()
        try:
            cursor.execute(SHOW_FUNCTIONS)
            names: list[str] = [str(column.name).lower() for column in cursor.description]
            rows: list[dict[str, str]] = [
                _text_row(names=names, row=row) for row in cursor.fetchall()
            ]
        finally:
            cursor.close()
        return [row for row in rows if row.get(BUILTIN_COLUMN) == BUILTIN_VALUE]

    def identity(self) -> tuple[tuple[str, str], ...]:
        """The session's account, user, role, warehouse, database and schema names, by kind."""
        cursor: Any = self._connection.cursor()
        try:
            row: tuple[object, ...] = cursor.execute(
                "SELECT " + ", ".join(function for _, function in IDENTITY_FUNCTIONS)
            ).fetchone()
        finally:
            cursor.close()
        return tuple(
            (kind, "" if value is None else str(value))
            for (kind, _), value in zip(IDENTITY_FUNCTIONS, row, strict=True)
        )

    def execute(self, statement: str) -> int | None:
        """Run setup or a mutation, returning the connector's DML count when available."""
        cursor: Any = self._connection.cursor()
        try:
            cursor.execute(statement)
            command: str = statement.split(maxsplit=1)[0].upper()
            if command == MERGE:
                names: tuple[str, ...] = tuple(
                    column.name.lower() for column in cursor.description or ()
                )
                row: tuple[int, ...] | None = cursor.fetchone()
                if (
                    not REQUIRED_MERGE_COUNTS <= set(names) <= MERGE_COUNTS
                    or len(names) != len(set(names))
                    or row is None
                    or len(row) != len(names)
                    or any(type(value) is not int or value < 0 for value in row)
                    or cursor.fetchone() is not None
                    or sum(row) != cursor.rowcount
                ):
                    raise RecorderError("missing or inconsistent MERGE row counts")
                return sum(row)
            if command in COUNTED_DML:
                count: int | None = cursor.rowcount
                return count
            return None
        except ProgrammingError as error:
            raise RecorderError(f"setup statement failed: {error_message(error)}") from error
        finally:
            cursor.close()

    def current_schema(self) -> str | None:
        """`CURRENT_SCHEMA()`, absent when none is in use."""
        value: object = self._scalar("SELECT CURRENT_SCHEMA()")
        return None if value is None else str(value)

    def session_parameters(self) -> dict[str, str]:
        """Every parameter's value as `SHOW PARAMETERS IN SESSION` reports it, by name."""
        cursor: Any = self._connection.cursor()
        try:
            cursor.execute(SHOW_SESSION_PARAMETERS)
            names: list[str] = [str(column.name).lower() for column in cursor.description]
            key: int = names.index(PARAMETER_KEY_COLUMN)
            value: int = names.index(PARAMETER_VALUE_COLUMN)
            return {str(row[key]).upper(): str(row[value]) for row in cursor.fetchall()}
        finally:
            cursor.close()

    def close(self) -> None:
        """Close the connection."""
        self._connection.close()

    def _scalar(self, statement: str) -> object:
        cursor: Any = self._connection.cursor()
        try:
            row: tuple[object, ...] | None = cursor.execute(statement).fetchone()
        finally:
            cursor.close()
        return None if row is None else row[0]


def _text_row(*, names: list[str], row: tuple[object, ...]) -> dict[str, str]:
    """A result row by lower-case column name, NULL as empty text."""
    return {
        name: "" if value is None else str(value) for name, value in zip(names, row, strict=True)
    }

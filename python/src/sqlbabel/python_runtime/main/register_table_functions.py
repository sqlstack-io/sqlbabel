"""Materialize a converted Python table call once per partition."""

from __future__ import annotations

from collections import Counter
from collections.abc import Mapping, Sequence
from typing import Any

from sqlbabel.python_runtime._helpers.crossing import is_whole_number, scalar_result
from sqlbabel.python_runtime.constants import PINNED_DUCKDB_VERSION
from sqlbabel.python_runtime.exceptions import (
    RegistrationError,
    TableColumnsError,
    TableHandlerError,
)
from sqlbabel.python_runtime.types import Handler


def register_table_functions(
    *, connection: Any, functions: Sequence[Mapping[str, Any]], handlers: Mapping[str, Handler]
) -> None:
    """Pass named columns to each handler and install its frame as a temporary relation."""
    import duckdb

    if duckdb.__version__ != PINNED_DUCKDB_VERSION:
        raise RegistrationError(f"SQLBabel's runtime needs duckdb {PINNED_DUCKDB_VERSION}")
    for function in functions:
        if function["name"] not in handlers:
            raise RegistrationError(f"function {function['name']}: no handler")
    for function in functions:
        name: str = function["name"]
        arguments: list[tuple[str, str]] = function["arguments"]
        returns: list[tuple[str, str]] = function["returns"]
        keys: list[str] = function["partition_keys"]
        result = connection.execute(function["argument_query"])
        partitions: dict[tuple[Any, ...], dict[str, list[Any]]] = {}
        for row in result.fetchall():
            key = row[: len(keys)]
            if key not in partitions:
                partitions[key] = {column: [] for column, _ in arguments}
            for (column, kind), value in zip(arguments, row[len(keys) :], strict=True):
                partitions[key][column].append(
                    int(value) if value is not None and is_whole_number(kind) else value
                )

        output: list[tuple[Any, ...]] = []
        expected = [column for column, _ in returns]
        for key, columns in partitions.items():
            try:
                frame = handlers[name](columns)
            except Exception as error:
                raise TableHandlerError(f"function {name}: {error}") from error
            actual = list(frame.columns)
            if Counter(actual) != Counter(expected):
                missing = [column for column in expected if column not in actual]
                extra = [column for column in actual if column not in expected]
                repeated = [column for column, count in Counter(actual).items() if count > 1]
                raise TableColumnsError(
                    f"function {name}: missing {missing}, extra {extra}, repeated {repeated}"
                )
            ordered = frame[expected]
            rows = (
                ordered.iter_rows()
                if hasattr(ordered, "iter_rows")
                else ordered.itertuples(index=False, name=None)
            )
            for values in rows:
                checked = tuple(
                    scalar_result(result=value, returns=kind)
                    for value, (_, kind) in zip(values, returns, strict=True)
                )
                output.append(key + checked)

        relation = '"' + function["relation"].replace('"', '""') + '"'
        fields = [f'"__key_{i}" {result.description[i][1]}' for i in range(len(keys))]
        for column, kind in returns:
            identifier = column.replace('"', '""')
            fields.append(f'"{identifier}" {duckdb.sqltype(kind)}')
        connection.execute(f"CREATE TEMP TABLE {relation} ({', '.join(fields)})")
        if output:
            placeholders = ", ".join("?" for _ in fields)
            connection.executemany(f"INSERT INTO {relation} VALUES ({placeholders})", output)

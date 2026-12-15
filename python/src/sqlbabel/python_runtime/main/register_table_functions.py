"""Materialize a converted Python table call once per partition."""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from typing import Any

from sqlbabel.python_runtime._helpers.crossing import is_whole_number
from sqlbabel.python_runtime._helpers.table_rows import partition_key, table_rows
from sqlbabel.python_runtime.constants import PINNED_DUCKDB_VERSION
from sqlbabel.python_runtime.exceptions import (
    RegistrationError,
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
        result: Any = connection.execute(function["argument_query"])
        partitions: dict[tuple[Any, ...], dict[str, list[Any]]] = {}
        for row in result.fetchall():
            key: tuple[Any, ...] = partition_key(row[: len(keys)])
            if key not in partitions:
                partitions[key] = {column: [] for column, _ in arguments}
            for (column, kind), value in zip(arguments, row[len(keys) :], strict=True):
                partitions[key][column].append(
                    int(value) if value is not None and is_whole_number(kind) else value
                )

        output: list[tuple[Any, ...]] = []
        for key, columns in partitions.items():
            try:
                frame: Any = handlers[name](columns)
            except Exception as error:
                raise TableHandlerError(f"function {name}: {error}") from error
            output.extend(key + row for row in table_rows(name=name, frame=frame, returns=returns))

        relation: str = '"' + function["relation"].replace('"', '""') + '"'
        fields: list[str] = [f'"__key_{i}" {result.description[i][1]}' for i in range(len(keys))]
        for column, kind in returns:
            identifier: str = column.replace('"', '""')
            fields.append(f'"{identifier}" {duckdb.sqltype(kind)}')
        connection.execute(f"CREATE TEMP TABLE {relation} ({', '.join(fields)})")
        if output:
            placeholders: str = ", ".join("?" for _ in fields)
            connection.executemany(f"INSERT INTO {relation} VALUES ({placeholders})", output)

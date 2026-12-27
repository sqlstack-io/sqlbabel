"""Running the sqlbabel command line next to the Python API."""

from __future__ import annotations

import json
import os
import sqlite3
import subprocess
from collections.abc import Mapping
from operator import attrgetter
from pathlib import Path
from typing import Any

from sqlbabel import CheckResult

#: The release command line `make python-api` builds next to the module.
COMMAND_ENV: str = "SQLBABEL_BIN"
#: The fields a `convert_function` report adds to what `sqlbabel function` prints on success.
REFUSAL_FIELDS: tuple[str, ...] = ("converted", "name", "refusals")

#: A schema of one relation, as the `schema` option holds it in memory.
SCHEMA: dict[str, list[list[str]]] = {
    "ORDERS": [["ORDER_ID", "NUMBER(38,0)"], ["PRICE", "NUMBER(10,2)"]]
}

#: The same relation as a project's source file declares it.
SOURCES: str = (
    "sources:\n  - name: orders\n    columns:\n"
    "      - name: order_id\n        type: NUMBER(38,0)\n"
    "      - name: price\n        type: NUMBER(10,2)\n"
)


def source_project(directory: Path) -> Path:
    """`directory` made a project declaring the test relation in `sources/`."""
    (directory / "sources").mkdir(parents=True)
    (directory / "sources" / "orders.yml").write_text(SOURCES)
    return directory


def command_report(sql: str, arguments: tuple[str, ...], directory: Path) -> dict[str, Any]:
    """What `sqlbabel convert --json` prints for `sql`, run in `directory`."""
    completed: subprocess.CompletedProcess[str] = subprocess.run(
        [os.environ[COMMAND_ENV], "convert", "--json", *arguments],
        input=sql,
        capture_output=True,
        text=True,
        cwd=directory,
        check=False,
    )
    return json.loads(completed.stdout)


def sqlite_rows(statements: tuple[tuple[str, Any], ...]) -> list[tuple[Any, ...]]:
    """The rows SQLite returns from the last of `statements`, each run with its bound values."""
    connection: sqlite3.Connection = sqlite3.connect(":memory:")
    rows: list[tuple[Any, ...]] = []
    for statement, values in statements:
        rows = connection.execute(statement, values).fetchall()
    connection.close()
    return rows


def typed(rows: list[tuple[Any, ...]]) -> list[tuple[tuple[str, Any], ...]]:
    """Each value of `rows` with its Python type, so `True` and `1` differ."""
    typed_rows: list[tuple[tuple[str, Any], ...]] = []
    for row in rows:
        typed_rows.append(tuple((type(value).__name__, value) for value in row))
    return typed_rows


def positions(result: CheckResult) -> tuple[tuple[int, int], ...]:
    """The line and column of each diagnostic of `result`."""
    return tuple(attrgetter("span.line", "span.column")(found) for found in result.diagnostics)


def function_schema(functions: tuple[tuple[str, dict[str, Any], str], ...]) -> dict[str, Any]:
    """A schema declaring each of `functions`, given as name, signature and body."""
    return {"functions": {name: signature for name, signature, _body in functions}}


def function_fields(report: Mapping[str, Any]) -> dict[str, Any]:
    """A `convert_function` report without the fields `sqlbabel function` prints only on refusal."""
    fields: dict[str, Any] = dict(report)
    for key in REFUSAL_FIELDS:
        del fields[key]
    return fields

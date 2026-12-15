"""Replay one statement through the Python functions a request file defines, for `sqlbabel verify`.

The functions register through the sqlbabel package's own runtime, `register_functions`, whose
files the replay writes beside this script, so a replay runs exactly what the package publishes.
"""

from __future__ import annotations

import json
import sys
from collections.abc import Mapping
from pathlib import Path
from typing import Any

from sqlbabel.python_runtime.main.register_functions import register_functions
from sqlbabel.python_runtime.types import Handler

RESULT_TABLE: str = "result"
TEXT_ENCODING: str = "utf-8"


def handler_from_source(source: str, handler: str) -> Handler:
    """The function named `handler` that Python `source` defines."""
    namespace: dict[str, Any] = {"__name__": f"sqlbabel_function_{handler}"}
    exec(compile(source, f"<function {handler}>", "exec"), namespace)
    return namespace[handler]


def replay(request: Mapping[str, Any]) -> None:
    """Run the request's statement with its functions, into a table of the request's database."""
    import duckdb

    if request["duckdb_version"].lstrip("v") != duckdb.__version__:
        Path(request["error"]).write_text(
            f"the Python replay runs duckdb {duckdb.__version__}, not the linked "
            f"{request['duckdb_version']}",
            encoding=TEXT_ENCODING,
        )
        return
    functions: list[Mapping[str, Any]] = list(request["functions"])
    handlers: dict[str, Handler] = {
        function["name"]: handler_from_source(function["source"], function["handler"])
        for function in functions
        if function["handler"]
    }
    connection = duckdb.connect(request["database"])
    try:
        connection.execute(f"SET TimeZone = '{request['time_zone']}'")
        connection.execute(f"SET default_null_order = '{request['null_order']}'")
        connection.execute("SET threads = 1")
        for statement in request["setup"]:
            connection.execute(statement)
        register_functions(connection=connection, functions=functions, handlers=handlers)
        try:
            connection.execute(f"CREATE TABLE {RESULT_TABLE} AS {request['sql']}")
        except duckdb.Error as error:
            Path(request["error"]).write_text(str(error), encoding=TEXT_ENCODING)
    finally:
        connection.close()


if __name__ == "__main__":
    replay(json.loads(Path(sys.argv[1]).read_text(encoding=TEXT_ENCODING)))

"""`sqlbabel.convert_function` converts SQL function bodies as `sqlbabel function` does."""

from __future__ import annotations

import json
import os
import subprocess
from decimal import Decimal
from pathlib import Path
from typing import Any

import duckdb
import pytest

import sqlbabel
from sqlbabel import ConvertOptions, FunctionConversion, SqlBabelError
from tests.unit.python.src.sqlbabel.api.main._test_types import (
    FunctionCommandTestCase,
    FunctionErrorTestCase,
    FunctionOverrideTestCase,
    FunctionRefusalTestCase,
    FunctionRunTestCase,
)
from tests.unit.python.src.sqlbabel.api.main.helpers import (
    COMMAND_ENV,
    function_fields,
    function_schema,
)

NUMBER: str = "NUMBER(38,0)"
ADD_ONE: tuple[str, dict[str, Any], str] = (
    "ADD_ONE",
    {"language": "sql", "arguments": [["QTY", NUMBER]], "returns": NUMBER},
    "qty + 1",
)


@pytest.mark.parametrize(
    "test_case",
    (
        FunctionRunTestCase(
            description="a scalar function",
            functions=(ADD_ONE,),
            query="SELECT add_one(41) AS n",
            expected_rows=[(Decimal(42),)],
        ),
        FunctionRunTestCase(
            description="a function calling another, created after it",
            functions=(
                ADD_ONE,
                (
                    "ADD_TWO",
                    {"language": "sql", "arguments": [["QTY", NUMBER]], "returns": NUMBER},
                    "add_one(add_one(qty))",
                ),
            ),
            query="SELECT add_two(40) AS n",
            expected_rows=[(Decimal(42),)],
        ),
        FunctionRunTestCase(
            description="a table function",
            functions=(
                (
                    "EVENS",
                    {
                        "language": "sql",
                        "arguments": [["FIRST", NUMBER]],
                        "returns": {"table": [["K", NUMBER]]},
                    },
                    "SELECT first AS k UNION ALL SELECT first + 2 AS k",
                ),
            ),
            query="SELECT k FROM TABLE(evens(CAST(2 AS NUMBER(38,0)))) ORDER BY k",
            expected_rows=[(Decimal(2),), (Decimal(4),)],
        ),
        FunctionRunTestCase(
            description="DB.S.F, a table function whose body names its columns in another order",
            functions=(
                (
                    "DB.S.F",
                    {
                        "language": "sql",
                        "arguments": [["QTY", NUMBER]],
                        "returns": {"table": [["K", NUMBER], ["J", NUMBER]]},
                    },
                    "SELECT qty AS j, qty + 1 AS k",
                ),
            ),
            query="SELECT k, j FROM TABLE(DB.S.F(CAST(41 AS NUMBER(38,0))))",
            expected_rows=[(Decimal(41), Decimal(42))],
        ),
        FunctionRunTestCase(
            description="S.F, a table function whose body names its columns in another order",
            functions=(
                (
                    "S.F",
                    {
                        "language": "sql",
                        "arguments": [["QTY", NUMBER]],
                        "returns": {"table": [["K", NUMBER], ["J", NUMBER]]},
                    },
                    "SELECT qty AS j, qty + 1 AS k",
                ),
            ),
            query="SELECT k, j FROM TABLE(S.F(CAST(41 AS NUMBER(38,0))))",
            expected_rows=[(Decimal(41), Decimal(42))],
        ),
        FunctionRunTestCase(
            description="F, a table function whose body names its columns in another order",
            functions=(
                (
                    "F",
                    {
                        "language": "sql",
                        "arguments": [["QTY", NUMBER]],
                        "returns": {"table": [["K", NUMBER], ["J", NUMBER]]},
                    },
                    "SELECT qty AS j, qty + 1 AS k",
                ),
            ),
            query="SELECT k, j FROM TABLE(F(CAST(41 AS NUMBER(38,0))))",
            expected_rows=[(Decimal(41), Decimal(42))],
        ),
        FunctionRunTestCase(
            description="a table function whose body names its column differently",
            functions=(
                (
                    "F",
                    {
                        "language": "sql",
                        "arguments": [["QTY", NUMBER]],
                        "returns": {"table": [["K", NUMBER]]},
                    },
                    "SELECT qty AS other_name",
                ),
            ),
            query="SELECT k FROM TABLE(f(CAST(41 AS NUMBER(38,0))))",
            expected_rows=[(Decimal(41),)],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_sql_function_when_converted_then_its_macro_runs_the_converted_call(
    test_case: FunctionRunTestCase,
) -> None:
    options: ConvertOptions = ConvertOptions(
        no_config=True, schema=function_schema(test_case.functions)
    )
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    for name, _signature, body in test_case.functions:
        function: FunctionConversion = sqlbabel.convert_function(
            name=name, body=body, options=options
        )
        assert function.converted, function.rendered
        for macro in function.macros:
            connection.execute(macro)
        connection.execute(
            f'CREATE TEMP MACRO "{name}"({", ".join(function.parameters)}) AS {function.body}'
        )
    query: sqlbabel.Conversion = sqlbabel.convert(sql=test_case.query, options=options)
    for macro in query.macros:
        connection.execute(macro)

    assert connection.execute(query.sql).fetchall() == test_case.expected_rows


@pytest.mark.parametrize(
    "test_case",
    (
        FunctionOverrideTestCase(
            description="with DuckDB's bind check",
            bind_check=True,
            expected_rows=[(Decimal(4),)],
        ),
        FunctionOverrideTestCase(
            description="without DuckDB's bind check",
            bind_check=False,
            expected_rows=[(Decimal(4),)],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_override_when_a_body_calls_the_function_it_replaces_then_the_macro_calls_the_override(
    test_case: FunctionOverrideTestCase, tmp_path: Path
) -> None:
    _ = (tmp_path / "hash_length.sql").write_text(
        "FUNCTION (\n  arguments (x VARCHAR),\n  returns NUMBER(19,0),\n"
        "  replaces HASH,\n  dialect duckdb\n);\nlength(x)\n"
    )
    options: ConvertOptions = ConvertOptions(
        no_config=True,
        schema={
            "functions": {
                "HASHED": {
                    "language": "sql",
                    "arguments": [["NAME", "VARCHAR"]],
                    "returns": "NUMBER(19,0)",
                }
            }
        },
        overrides=tmp_path,
        bind_check=test_case.bind_check,
    )
    function: FunctionConversion = sqlbabel.convert_function(
        name="HASHED", body="HASH(name)", options=options
    )
    assert function.converted, function.rendered
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    for macro in function.macros:
        connection.execute(macro)
    connection.execute(
        f'CREATE TEMP MACRO "HASHED"({", ".join(function.parameters)}) AS {function.body}'
    )
    query: sqlbabel.Conversion = sqlbabel.convert(sql="SELECT hashed('abcd') AS n", options=options)
    for macro in query.macros:
        connection.execute(macro)

    assert connection.execute(query.sql).fetchall() == test_case.expected_rows


@pytest.mark.parametrize(
    "test_case",
    (
        FunctionRefusalTestCase(
            description="a body reading a relation the schema does not declare",
            signature={"language": "sql", "arguments": [["QTY", NUMBER]], "returns": NUMBER},
            body="(SELECT MAX(order_id) FROM orders)",
            expected_code="SBL0004",
            expected_label="relation `ORDERS` has no known columns",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_unconvertible_body_when_converted_then_it_is_refused_with_its_diagnostic(
    test_case: FunctionRefusalTestCase,
) -> None:
    function: FunctionConversion = sqlbabel.convert_function(
        name="LATEST",
        body=test_case.body,
        options=ConvertOptions(
            no_config=True, schema={"functions": {"LATEST": test_case.signature}}
        ),
        path="latest.sql",
    )

    assert (
        function.converted,
        function.body,
        [(found.code, found.label) for found in function.diagnostics],
        "latest.sql" in function.rendered,
    ) == (False, "", [(test_case.expected_code, test_case.expected_label)], True)


@pytest.mark.parametrize(
    "test_case",
    (
        FunctionCommandTestCase(
            description="a scalar function relying on a known difference",
            header=f"FUNCTION (\n  arguments (qty {NUMBER}),\n  returns {NUMBER},\n);\n\n",
            body="qty + 1\n",
            expected_divergences={"numeric_range": ("node:add",)},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_project_function_when_converted_then_report_matches_command_line(
    test_case: FunctionCommandTestCase, tmp_path: Path
) -> None:
    functions: Path = tmp_path / "functions" / "sql"
    functions.mkdir(parents=True)
    _ = (functions / "add_one.sql").write_text(test_case.header + test_case.body)
    _ = (tmp_path / "body.sql").write_text(test_case.body)
    completed: subprocess.CompletedProcess[str] = subprocess.run(
        [os.environ[COMMAND_ENV], "function", "--no-config", "--name", "ADD_ONE", "body.sql"],
        capture_output=True,
        text=True,
        cwd=tmp_path,
        check=False,
    )
    function: FunctionConversion = sqlbabel.convert_function(
        name="ADD_ONE",
        body=test_case.body,
        options=ConvertOptions(project=tmp_path, no_config=True),
    )

    assert (completed.returncode, function_fields(function.report), function.divergences) == (
        0,
        json.loads(completed.stdout),
        test_case.expected_divergences,
    )


@pytest.mark.parametrize(
    "test_case",
    (
        FunctionErrorTestCase(
            description="a function the schema does not declare",
            name="MISSING",
            options=ConvertOptions(no_config=True, schema=function_schema((ADD_ONE,))),
            expected_message="no function MISSING is declared",
        ),
        FunctionErrorTestCase(
            description="another source dialect",
            name="ADD_ONE",
            options=ConvertOptions(
                no_config=True, schema=function_schema((ADD_ONE,)), dialect="databricks"
            ),
            expected_message="convert_function converts Snowflake function bodies",
        ),
        FunctionErrorTestCase(
            description="bindings, which apply to queries",
            name="ADD_ONE",
            options=ConvertOptions(
                no_config=True, schema=function_schema((ADD_ONE,)), bindings={"$1": "2"}
            ),
            expected_message="convert_function takes no bindings or view",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_unusable_request_when_converting_a_function_then_it_raises(
    test_case: FunctionErrorTestCase,
) -> None:
    with pytest.raises(SqlBabelError, match=test_case.expected_message):
        _ = sqlbabel.convert_function(
            name=test_case.name, body="qty + 1", options=test_case.options
        )

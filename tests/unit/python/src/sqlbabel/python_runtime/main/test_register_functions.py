"""`sqlbabel.register_functions` runs handlers as converted SQL calls them, by ABI."""

from __future__ import annotations

import datetime
import re
from decimal import Decimal

import duckdb
import pytest

import sqlbabel
from sqlbabel import RegistrationError
from tests.unit.python.src.sqlbabel.python_runtime.main._test_types import (
    CallTestCase,
    CrossingTestCase,
    RegistrationTestCase,
    VolatilityTestCase,
)
from tests.unit.python.src.sqlbabel.python_runtime.main.helpers import function, never_called

_ZONED: datetime.datetime = datetime.datetime(2026, 1, 1, 10, 0, 0, 500, tzinfo=datetime.UTC)


@pytest.mark.parametrize(
    "test_case",
    (
        CallTestCase(
            description="scalar-v1 text in and out",
            function=function(),
            handler=lambda text: text.upper() + "!",
            sql="SELECT F('ok')",
            expected_value="OK!",
        ),
        CallTestCase(
            description="scalar-v1 NUMBER of scale 0 reaches the handler as an int",
            function=function(arguments=("DECIMAL(38,0)",)),
            handler=lambda number: type(number).__name__,
            sql="SELECT F(CAST(7 AS DECIMAL(38,0)))",
            expected_value="int",
        ),
        CallTestCase(
            description="scalar-v1 NUMBER with a scale reaches the handler as a Decimal",
            function=function(arguments=("DECIMAL(10,2)",)),
            handler=lambda number: repr(number),
            sql="SELECT F(CAST(7.25 AS DECIMAL(10,2)))",
            expected_value="Decimal('7.25')",
        ),
        CallTestCase(
            description="scalar-v1 FLOAT result crosses as its repr text",
            function=function(arguments=("DOUBLE",), returns="DOUBLE"),
            handler=lambda number: number / 3,
            sql="SELECT F(CAST(1 AS DOUBLE))",
            expected_value="0.3333333333333333",
        ),
        CallTestCase(
            description="scalar-v1 int result within 2^53 crosses into FLOAT",
            function=function(returns="DOUBLE"),
            handler=lambda _text: 2**53,
            sql="SELECT F('x')",
            expected_value="9007199254740992.0",
        ),
        CallTestCase(
            description="scalar-v1 Decimal within the declared scale",
            function=function(returns="DECIMAL(10,2)"),
            handler=lambda _text: Decimal("1.25"),
            sql="SELECT F('x')",
            expected_value=Decimal("1.25"),
        ),
        CallTestCase(
            description="scalar-v1 BOOLEAN result",
            function=function(returns="BOOLEAN"),
            handler=lambda text: text == "yes",
            sql="SELECT F('yes')",
            expected_value=True,
        ),
        CallTestCase(
            description="variant-json-v1 result is JSON text, keys sorted, None as null",
            function=function(abi="variant-json-v1"),
            handler=lambda text: {"b": 1, "a": [True, None, text], 3: Decimal("2.50")},
            sql="SELECT F('x')",
            expected_value='{"3":"2.50","a":[true,null,"x"],"b":1}',
        ),
        CallTestCase(
            description="variant-json-v1 None result is JSON null",
            function=function(abi="variant-json-v1"),
            handler=lambda _text: None,
            sql="SELECT F('x')",
            expected_value="null",
        ),
        CallTestCase(
            description="returns_null gives NULL for a NULL argument without calling the handler",
            function=function(null_input="returns_null"),
            handler=never_called,
            sql="SELECT F(CAST(NULL AS VARCHAR))",
            expected_value=None,
        ),
        CallTestCase(
            description="called on NULL input passes None to the handler",
            function=function(),
            handler=lambda text: repr(text),
            sql="SELECT F(CAST(NULL AS VARCHAR))",
            expected_value="None",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_reported_function_when_sql_calls_it_then_values_cross_as_in_snowflake(
    test_case: CallTestCase,
) -> None:
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    sqlbabel.register_functions(
        connection=connection, functions=[test_case.function], handlers={"F": test_case.handler}
    )

    assert connection.execute(test_case.sql).fetchone() == (test_case.expected_value,)


@pytest.mark.parametrize(
    "test_case",
    (
        CrossingTestCase(
            description="an int returned as VARCHAR",
            function=function(),
            handler=lambda _text: 5,
            sql="SELECT F('x')",
            expected_message="python_value_crossing: a Python int 5 returned as VARCHAR",
        ),
        CrossingTestCase(
            description="a Decimal beyond the declared scale",
            function=function(returns="DECIMAL(10,2)"),
            handler=lambda _text: Decimal("1.234"),
            sql="SELECT F('x')",
            expected_message=(
                "python_value_crossing: a Python Decimal Decimal('1.234') returned as DECIMAL(10,2)"
            ),
        ),
        CrossingTestCase(
            description="an int beyond 2^53 as FLOAT",
            function=function(returns="DOUBLE"),
            handler=lambda _text: 2**53 + 1,
            sql="SELECT F('x')",
            expected_message="python_value_crossing: a Python int 9007199254740993 returned as DOUBLE",
        ),
        CrossingTestCase(
            description="a set in a VARIANT",
            function=function(abi="variant-json-v1"),
            handler=lambda _text: {1},
            sql="SELECT F('x')",
            expected_message="python_value_crossing: a Python set in a VARIANT",
        ),
        CrossingTestCase(
            description="a zoned datetime in a VARIANT",
            function=function(abi="variant-json-v1"),
            handler=lambda _text: _ZONED,
            sql="SELECT F('x')",
            expected_message="python_value_crossing: a Python datetime with a time zone in a VARIANT",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_value_no_recording_shows_when_it_crosses_then_the_call_raises_python_value_crossing(
    test_case: CrossingTestCase,
) -> None:
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    sqlbabel.register_functions(
        connection=connection, functions=[test_case.function], handlers={"F": test_case.handler}
    )

    with pytest.raises(duckdb.Error, match=re.escape(test_case.expected_message)):
        connection.execute(test_case.sql).fetchall()


@pytest.mark.parametrize(
    "test_case",
    (
        VolatilityTestCase(
            description="volatile, Snowflake's default, has side effects",
            volatility="volatile",
            expected_side_effects=True,
        ),
        VolatilityTestCase(
            description="immutable has none",
            volatility="immutable",
            expected_side_effects=False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_function_s_volatility_when_registered_then_duckdb_may_fold_only_immutable_ones(
    test_case: VolatilityTestCase,
) -> None:
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    sqlbabel.register_functions(
        connection=connection,
        functions=[function(volatility=test_case.volatility)],
        handlers={"F": never_called},
    )

    assert connection.execute(
        "SELECT has_side_effects FROM duckdb_functions() WHERE function_name = 'F'"
    ).fetchall() == [(test_case.expected_side_effects,)]


@pytest.mark.parametrize(
    "test_case",
    (
        RegistrationTestCase(
            description="an unknown ABI is refused by name",
            abi="scalar-v2",
            duckdb_version=duckdb.__version__,
            handler_names=("F", "G"),
            expected_message="function F: unknown ABI `scalar-v2`",
        ),
        RegistrationTestCase(
            description="another duckdb release is refused",
            abi="scalar-v1",
            duckdb_version="1.4.0",
            handler_names=("F", "G"),
            expected_message="duckdb 1.4.0 is installed; SQLBabel's runtime needs 2.0.0",
        ),
        RegistrationTestCase(
            description="a function without a handler is refused by name",
            abi="scalar-v1",
            duckdb_version=duckdb.__version__,
            handler_names=("G",),
            expected_message="function F: no handler",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_function_the_runtime_cannot_honour_when_registered_then_it_refuses_registering_any(
    test_case: RegistrationTestCase, monkeypatch: pytest.MonkeyPatch
) -> None:
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    monkeypatch.setattr(duckdb, "__version__", test_case.duckdb_version)

    with pytest.raises(RegistrationError, match=re.escape(test_case.expected_message)):
        sqlbabel.register_functions(
            connection=connection,
            functions=[{**function(abi="scalar-v1"), "name": "G"}, function(abi=test_case.abi)],
            handlers=dict.fromkeys(test_case.handler_names, never_called),
        )

    assert connection.execute(
        "SELECT count(*) FROM duckdb_functions() WHERE function_name IN ('F', 'G')"
    ).fetchone() == (0,)

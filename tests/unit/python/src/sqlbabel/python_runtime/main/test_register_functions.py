"""`sqlbabel.register_functions` runs handlers as converted SQL calls them, by ABI."""

from __future__ import annotations

import datetime
import hashlib
import re
import tomllib
from decimal import Decimal
from pathlib import Path
from typing import Any

import duckdb
import pytest

import sqlbabel
from sqlbabel import RegistrationError
from sqlbabel.python_runtime.constants import PINNED_DUCKDB_VERSION
from tests.unit.python.src.sqlbabel.python_runtime.main._test_types import (
    CallTestCase,
    CrossingTestCase,
    QualifiedCallTestCase,
    QualifiedRefusalTestCase,
    RegistrationTestCase,
    RuntimeExtraTestCase,
    VolatilityTestCase,
)
from tests.unit.python.src.sqlbabel.python_runtime.main.helpers import function, never_called

_SHOUT: dict[str, Any] = {
    "language": "python",
    "arguments": [["TEXT", "VARCHAR"]],
    "returns": "VARCHAR",
}
_QUALIFIED_SCHEMA: dict[str, Any] = {
    "relations": {"ORDERS": [["STATUS", "VARCHAR"]]},
    "functions": {"ANALYTICS.DEV.SHOUT": _SHOUT, "ANALYTICS.PROD.SHOUT": _SHOUT},
}
_HANDLERS: dict[str, Any] = {
    "ANALYTICS.DEV.SHOUT": lambda text: None if text is None else text.upper() + "!",
    "ANALYTICS.PROD.SHOUT": lambda text: None if text is None else "prod " + text,
}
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
            expected_message="duckdb 1.4.0 is installed; SQLBabel's runtime needs 2.0.1",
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


@pytest.mark.parametrize(
    "test_case",
    (
        QualifiedCallTestCase(
            description="a call by database, schema and name runs its handler, NULL included",
            sql="SELECT analytics.dev.shout(status) AS loud FROM orders",
            session={},
            bind_check=False,
            expected_rows=(("COMPLETED!",), (None,)),
        ),
        QualifiedCallTestCase(
            description="the bind check binds the qualified call too",
            sql="SELECT analytics.dev.shout(status) AS loud FROM orders",
            session={},
            bind_check=True,
            expected_rows=(("COMPLETED!",), (None,)),
        ),
        QualifiedCallTestCase(
            description="a same-name function in another schema runs its own handler",
            sql="SELECT analytics.prod.shout(status) AS loud FROM orders",
            session={},
            bind_check=False,
            expected_rows=(("prod completed",), (None,)),
        ),
        QualifiedCallTestCase(
            description="a quoted schema folded by the session runs once, as it is written once",
            sql='SELECT analytics."dev".shout(status) AS loud FROM orders',
            session={"QUOTED_IDENTIFIERS_IGNORE_CASE": "TRUE"},
            bind_check=False,
            expected_rows=(("COMPLETED!",), (None,)),
        ),
        QualifiedCallTestCase(
            description="a call by schema and name takes the session's database",
            sql="SELECT dev.shout(status) AS loud FROM orders",
            session={"DATABASE": "ANALYTICS"},
            bind_check=False,
            expected_rows=(("COMPLETED!",), (None,)),
        ),
        QualifiedCallTestCase(
            description="digest sizes share a handler and preserve UTF-8 bytes and NULLs",
            sql="""SELECT SHA2('é', 224) AS small_digest, SHA2_HEX('', 384) AS medium_digest,
                          SHA2_BINARY('a', 512) AS large_digest, SHA2(NULL, 512) AS absent""",
            session={},
            bind_check=True,
            expected_rows=(
                (
                    hashlib.sha224("é".encode()).hexdigest(),
                    hashlib.sha384(b"").hexdigest(),
                    hashlib.sha512(b"a").digest(),
                    None,
                ),
            ),
        ),
        QualifiedCallTestCase(
            description="XML helpers coexist with project handlers and leave JSON objects alone",
            sql="""SELECT analytics.dev.shout(status) AS loud,
                          TYPEOF(PARSE_JSON('{"@":"line","$":7}')) AS ordinary,
                          TYPEOF(XMLGET(PARSE_XML('<a><b/><b>7</b></a>'), 'b', 1)) AS child,
                          CHECK_XML('<b/>') AS diagnostic,
                          XMLGET(PARSE_XML('<a/>'), 'missing') IS NULL AS absent
                   FROM orders ORDER BY status NULLS LAST""",
            session={},
            bind_check=True,
            expected_rows=(
                ("COMPLETED!", "OBJECT", "XML", None, True),
                (None, "OBJECT", "XML", None, True),
            ),
        ),
        QualifiedCallTestCase(
            description="XML fields keep attributes and nested children through an ordinary object",
            sql="""SELECT TYPEOF(x) AS wrapper, XMLGET(x:xml, 'item') AS child,
                          XMLGET(XMLGET(x:xml, 'item'), 'part') AS nested,
                          XMLGET(x:xml, 'absent') AS missing
                   FROM (SELECT OBJECT_CONSTRUCT('xml',
                         PARSE_XML('<doc><item id="7"><part>a</part></item></doc>')) AS x)""",
            session={},
            bind_check=True,
            expected_rows=(
                ("OBJECT", '<item id="7"><part>a</part></item>', "<part>a</part>", None),
            ),
        ),
        QualifiedCallTestCase(
            description="bounded XML casts measure the rendered markup",
            sql="""SELECT PARSE_XML('<x>1</x>')::VARCHAR(8) AS exact_width,
                          PARSE_XML('<x>1</x>')::VARCHAR(100) AS wider""",
            session={},
            bind_check=True,
            expected_rows=(("<x>1</x>", "<x>1</x>"),),
        ),
        QualifiedCallTestCase(
            description="XML results retain decimal scale while TO_JSON normalizes it",
            sql="""SELECT XMLGET(PARSE_XML(STR => '<a><b>1.50</b></a>'), 'b') AS child,
                          TO_JSON(PARSE_XML('<b>1.50</b>')) AS doc""",
            session={},
            bind_check=True,
            expected_rows=(("<b>1.50</b>", '{"$":1.5,"@":"b"}'),),
        ),
        QualifiedCallTestCase(
            description="TO_XML distinguishes typed JSON children from XML markup",
            sql="""SELECT TO_XML(PARSE_JSON('{"z":null,"a":[true," <&>"]}')) AS generated,
                          TO_XML(PARSE_XML('<r xml:space="preserve"><a> x </a><b/></r>')) AS markup""",
            session={},
            bind_check=True,
            expected_rows=(
                (
                    '<SnowflakeData type="OBJECT"><a type="ARRAY"><e type="BOOLEAN">true</e>'
                    '<e type="VARCHAR" xml:space="preserve"> &lt;&amp;&gt;</e></a>'
                    '<z type="NULL_VALUE" xsi:nil="true"/></SnowflakeData>',
                    '<r><a xml:space="preserve"> x </a><b></b></r>',
                ),
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_qualified_call_to_a_project_function_when_converted_and_registered_then_it_runs(
    test_case: QualifiedCallTestCase,
) -> None:
    conversion: sqlbabel.Conversion = sqlbabel.convert(
        sql=test_case.sql,
        options=sqlbabel.ConvertOptions(
            no_config=True,
            schema=_QUALIFIED_SCHEMA,
            session=test_case.session,
            python_runtime=True,
            bind_check=test_case.bind_check,
        ),
    )
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    connection.execute(
        'CREATE TABLE "ORDERS" AS SELECT * FROM (VALUES (\'completed\'), (NULL)) AS v("STATUS")'
    )
    sqlbabel.register_functions(
        connection=connection,
        functions=conversion.report["python_functions"],
        handlers=_HANDLERS,
    )
    for macro in conversion.macros:
        connection.execute(macro)

    assert conversion.converted, conversion.report["refusals"]
    assert tuple(connection.execute(conversion.sql).fetchall()) == test_case.expected_rows


@pytest.mark.parametrize(
    "test_case",
    (
        QualifiedRefusalTestCase(
            description="a project handler cannot replace the built-in digest",
            sql="SELECT SHA2('a', 384) AS digest",
            expected_refusal="reserved digest handler",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_shadowing_handler_when_registering_a_digest_then_it_refuses(
    test_case: QualifiedRefusalTestCase,
) -> None:
    conversion: sqlbabel.Conversion = sqlbabel.convert(
        sql=test_case.sql,
        options=sqlbabel.ConvertOptions(no_config=True, python_runtime=True),
    )
    assert conversion.report["python_functions"][0]["abi"] == "digest-v1"
    with (
        duckdb.connect() as connection,
        pytest.raises(RegistrationError, match=test_case.expected_refusal),
    ):
        sqlbabel.register_functions(
            connection=connection,
            functions=conversion.report["python_functions"],
            handlers={"__sqlbabel_sha2": never_called},
        )


@pytest.mark.parametrize(
    "test_case",
    (
        QualifiedRefusalTestCase(
            description="an XML content path may contain a scalar instead of an element",
            sql="SELECT TO_XML(GET(PARSE_XML('<r>hello</r>'), '$')) AS child",
            expected_refusal="unsupported XML arguments",
        ),
        QualifiedRefusalTestCase(
            description="a call to a function the schema does not declare refuses, naming it",
            sql="SELECT analytics.staging.shout(status) AS loud FROM orders",
            expected_refusal="the function `ANALYTICS.STAGING.SHOUT` is not in the schema",
        ),
        QualifiedRefusalTestCase(
            description="a call by schema and name matching two databases refuses, naming both",
            sql="SELECT dev.shout(status) AS loud FROM orders",
            expected_refusal="function `DEV.SHOUT` matches `ANALYTICS.DEV.SHOUT`, `OTHER.DEV.SHOUT`",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_qualified_call_no_schema_function_answers_when_converting_then_it_refuses_naming_it(
    test_case: QualifiedRefusalTestCase,
) -> None:
    conversion: sqlbabel.Conversion = sqlbabel.convert(
        sql=test_case.sql,
        options=sqlbabel.ConvertOptions(
            no_config=True,
            schema={
                **_QUALIFIED_SCHEMA,
                "functions": {**_QUALIFIED_SCHEMA["functions"], "OTHER.DEV.SHOUT": _SHOUT},
            },
            python_runtime=True,
            bind_check=False,
        ),
    )
    reasons: str = str([refusal["reason"] for refusal in conversion.report["refusals"]])

    assert not conversion.converted
    assert test_case.expected_refusal in reasons
    assert "METHOD" not in reasons.upper()


@pytest.mark.parametrize(
    "test_case",
    (
        RuntimeExtraTestCase(
            description="the runtime extra pins DuckDB and includes NumPy for function registration",
            extra="runtime",
            expected_requirements=(f"duckdb=={PINNED_DUCKDB_VERSION}", "numpy"),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_the_package_extras_when_read_then_they_pin_the_duckdb_the_runtime_needs(
    test_case: RuntimeExtraTestCase,
) -> None:
    pyproject: Path = Path(__file__).resolve().parents[7] / "python" / "pyproject.toml"
    extras: dict[str, list[str]] = tomllib.loads(pyproject.read_text(encoding="utf-8"))["project"][
        "optional-dependencies"
    ]

    assert tuple(extras[test_case.extra]) == test_case.expected_requirements

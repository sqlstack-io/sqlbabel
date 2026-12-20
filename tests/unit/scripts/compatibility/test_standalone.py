"""Check command refusals separately from successful source execution."""

import json
import os
from pathlib import Path

import duckdb
import pytest

import sqlbabel
from scripts.compatibility._helpers.inputs import standalone_refusals
from scripts.compatibility.constants import LITERAL_EXECUTION, METRIC_ASSOCIATIONS
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import ScriptTestCase, SessionTestCase


@pytest.mark.parametrize(
    "test_case",
    (ScriptTestCase("default", False, 1), ScriptTestCase("strict", True, 1)),
    ids=lambda case: case.description,
)
def test_given_standalone_statements_when_converting_then_driver_results_do_not_count(
    test_case: ScriptTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    baseline: Row = json.loads(Path("coverage/translation/results-baseline.json").read_text())
    items: dict[str, Row] = standalone_refusals(snapshot=root, forms=baseline["forms"])
    assert len(items) == 62
    assert sum("case_id" in item for item in items.values()) == 21
    assert items["sf.dml.copy-files.from-select-from"]["steps"] == [13, 14]
    assert items["sf.ddl.alter-stage.refresh"]["steps"] == [10, 11]
    restored: Row = items["sf.ddl.undrop-stage"]["source_observation"]
    steps: list[Row] = json.loads((root / restored["receipt"]).read_text())["steps"]
    assert steps[24]["rows"] == []
    assert steps[29]["rows"] == steps[20]["rows"] == [["2", "11"], ["7", "-3"]]
    assert 30 in restored["steps"]
    transfer: Row = items["sf.dml.get"]["source_observation"]
    files: Row = json.loads((root / transfer["receipt"]).read_text())
    assert files["downloaded_utf8"] == files["uploaded_utf8"] == "7,-3\n2,11\n"
    assert (
        sum(item["outcome"] != "refused" for item in items.values()) == test_case.expected_partial
    )
    bindings: list[Row] = items["sf.expressions.bind-variables"]["bindings"]
    assert [b["sql"] for b in bindings] == ["SELECT ?", "SELECT :1"]
    assert all(b["parameters"] == [17] and b["snowflake"] == [["17"]] for b in bindings)
    semantic: list[Row] = items["sf.query.semantic-view"]["commands"]
    assert semantic[0]["rows"] == [["18"]]
    assert semantic[2]["rows"] == [["2"], ["5"], ["11"]]
    assert semantic[3]["rows"] == [["A", "7"], ["B", "11"]]
    assert [c["rows"] for c in items["sf.query.at-before.iceberg-version"]["commands"]] == [
        [["7"]],
        [["7"]],
    ]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    for metric in METRIC_ASSOCIATIONS.values():
        assert "ADD DATA METRIC FUNCTION" in items[metric]["sql"]
        assert "rows" not in items[metric]
    literal: Row = items.pop(LITERAL_EXECUTION)
    read: sqlbabel.Conversion = sqlbabel.convert(sql=literal["sql"], options=options)
    assert read.converted and literal["outcome"] == "partial"
    with duckdb.connect() as connection:
        assert [[str(value)] for (value,) in connection.execute(read.sql).fetchall()] == literal[
            "rows"
        ]
    for form, item in items.items():
        for command in item.get("bindings", item.get("commands", [item])):
            assert "source_error" not in command
            conversion: sqlbabel.Conversion = sqlbabel.convert(sql=command["sql"], options=options)
            assert not conversion.converted and not conversion.sql, form
            assert [d.code for d in conversion.diagnostics] == command["refusals"], form
    baseline["forms"]["sf.expressions.bind-variables"] = "matching"
    with pytest.raises(InputMismatch, match="bind-variables"):
        standalone_refusals(snapshot=root, forms=baseline["forms"])


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 1), SessionTestCase("strict", True, 1)),
    ids=lambda case: case.description,
)
def test_given_local_context_when_reading_the_search_path_then_public_is_last(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads(
        (root / "convert/snowflake/sessions/receipts/context.json").read_text()
    )["steps"]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    creation: str = steps[0]["sql"].removesuffix(" COMMENT = 'inventory'")
    script: str = "; ".join([creation, *(step["sql"] for step in steps[1:12])])
    read: sqlbabel.Conversion = sqlbabel.convert(sql=script, options=options)
    assert read.converted
    with duckdb.connect() as connection:
        commands: list[str] = read.sql.split(";")
        connection.execute(";".join(commands[:4]))
        for offset in (4, 7, 10):
            assert len(steps[offset]["rows"]) == test_case.expected_rows
            connection.execute(commands[offset])
            assert [
                list(row) for row in connection.execute(commands[offset + 1]).fetchall()
            ] == steps[offset]["rows"]
            assert connection.execute(commands[offset + 2]).fetchone()[0] == json.loads(
                steps[offset + 1]["rows"][0][0]
            )
    assert not sqlbabel.convert(
        sql=f"{creation}; USE SCHEMA PRODUCTS.UNKNOWN", options=options
    ).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 1), SessionTestCase("strict", True, 1)),
    ids=lambda case: case.description,
)
def test_given_local_variables_when_reading_then_case_and_unset_are_distinct(
    test_case: SessionTestCase,
) -> None:
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    setup: str = "SET (units_a, units_b) = (7, -11); "
    for query, expected in (
        ("SELECT GETVARIABLE('UNITS_A') AS a, GETVARIABLE('units_a') AS b", ("7", None)),
        ("SELECT GETVARIABLE('UNITS_B'), GETVARIABLE(NULL)", ("-11", None)),
        ("SELECT $UNITS_A, $UNITS_B", (7, -11)),
        (
            "UNSET (units_a, units_b); SELECT GETVARIABLE('UNITS_A'), GETVARIABLE('UNITS_B')",
            (None, None),
        ),
    ):
        read: sqlbabel.Conversion = sqlbabel.convert(sql=setup + query, options=options)
        assert read.converted
        with duckdb.connect() as connection:
            assert connection.execute(read.sql).fetchall() == [expected] * test_case.expected_rows
    assert not sqlbabel.convert(
        sql=setup + "SELECT GETVARIABLE('OTHER')", options=options
    ).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 1), SessionTestCase("strict", True, 1)),
    ids=lambda case: case.description,
)
def test_given_nested_queries_when_converting_then_only_closed_integer_reads_run(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads(
        (root / "convert/snowflake/sessions/receipts/context.json").read_text()
    )["steps"]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    for step in steps[19:21]:
        assert len(step["rows"]) == test_case.expected_rows
        read: sqlbabel.Conversion = sqlbabel.convert(sql=step["sql"], options=options)
        assert read.converted
        with duckdb.connect() as connection:
            assert [[str(value)] for (value,) in connection.execute(read.sql).fetchall()] == step[
                "rows"
            ]
    assigned: sqlbabel.Conversion = sqlbabel.convert(
        sql="SET q = 'SELECT 23'; EXECUTE IMMEDIATE $q", options=options
    )
    with duckdb.connect() as connection:
        assert connection.execute(assigned.sql).fetchall() == [(23,)]
    for sql in (
        steps[19]["sql"].replace(":stmt", ":other"),
        steps[20]["sql"].replace("TABLE(res)", "TABLE(other)"),
        "EXECUTE IMMEDIATE 'SELECT 1; SELECT 2'",
        "EXECUTE IMMEDIATE 'SELECT 1' USING (x)",
        "EXECUTE IMMEDIATE 'DROP TABLE orders'",
        "SET q = 'SELECT 23'; EXECUTE IMMEDIATE $other",
    ):
        assert not sqlbabel.convert(sql=sql, options=options).converted

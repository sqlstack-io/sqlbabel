"""Check command refusals separately from successful source execution."""

import json
import os
from pathlib import Path

import duckdb
import pytest

import sqlbabel
from scripts.compatibility._helpers.inputs import standalone_refusals
from scripts.compatibility.constants import (
    LITERAL_EXECUTION,
    METRIC_ASSOCIATIONS,
    MODEL_RECEIPT,
    SESSION_RECEIPT,
    STAGE_RECEIPT,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import ScriptTestCase, SessionTestCase


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 4), SessionTestCase("strict", True, 4)),
    ids=lambda case: case.description,
)
def test_given_a_retained_stage_when_restored_then_only_remaining_files_are_visible(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    receipt: Path = (root / STAGE_RECEIPT).with_name("projections.json")
    steps: list[Row] = json.loads(receipt.read_text())["steps"]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    setup: str = "; ".join(steps[n - 1]["sql"] for n in (7, 9, 13, 14, 15, 17, 22, 24, 26))
    reads: list[Row] = steps[29:33]
    assert len(reads) == test_case.expected_rows
    for step in reads:
        sql: str = f"{setup}; {step['sql']}".replace("PRODUCTS.INVENTORY.", "")
        result: sqlbabel.Conversion = sqlbabel.convert(sql=sql, options=options)
        assert result.converted
        with duckdb.connect() as db:
            rows: list[list[str]] = []
            for row in db.execute(result.sql).fetchall():
                rows.append(list(map(str, row)))
            assert rows == step["rows"]
        for changed in (
            sql.replace("UNDROP STAGE INBOX", "UNDROP STAGE OTHER"),
            sql.replace("REMOVE @INBOX/gone.csv", "REMOVE @INBOX/Gone.csv"),
            sql.replace("right.csv", "left.csv"),
        ):
            assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 1), SessionTestCase("strict", True, 1)),
    ids=lambda case: case.description,
)
def test_given_a_local_tag_when_reading_then_later_writes_are_invisible(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / MODEL_RECEIPT).read_text())["sessions"][0]["steps"]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    setup: str = "; ".join(step["sql"] for step in steps[9:14])
    for step in steps[14:16]:
        sql: str = f"{setup}; {step['sql']}"
        read: sqlbabel.Conversion = sqlbabel.convert(sql=sql, options=options)
        assert read.converted
        with duckdb.connect() as connection:
            rows: list[tuple] = connection.execute(read.sql).fetchall()
            assert len(rows) == test_case.expected_rows
            assert [[str(value)] for (value,) in rows] == step["rows"]
            assert [
                [str(value)]
                for (value,) in connection.execute("SELECT id FROM prices ORDER BY 1").fetchall()
            ] == steps[13]["rows"]
        assert not sqlbabel.convert(sql=sql.replace("'m'", "'M'"), options=options).converted
        assert not sqlbabel.convert(sql=sql.replace("'m'", "123"), options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 5), SessionTestCase("strict", True, 5)),
    ids=lambda case: case.description,
)
def test_given_a_local_model_when_reading_then_facts_and_metrics_keep_their_grain(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / MODEL_RECEIPT).read_text())["sessions"][0]["steps"]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    setup: str = "; ".join(step["sql"] for step in steps[:3])
    reads: list[Row] = steps[3:8]
    assert len(reads) == test_case.expected_rows
    for step in reads:
        conversion: sqlbabel.Conversion = sqlbabel.convert(
            sql=f"{setup}; {step['sql']}", options=options
        )
        assert conversion.converted
        with duckdb.connect() as connection:
            rows: list[tuple] = connection.execute(conversion.sql).fetchall()
            for actual, expected in zip(rows, step["rows"], strict=True):
                assert [str(cell) for cell in actual] == expected
    assert not sqlbabel.convert(sql=f"{setup}; {steps[8]['sql']}", options=options).converted
    mismatched: str = steps[3]["sql"].replace("orders.total", "other.total")
    assert not sqlbabel.convert(sql=f"{setup}; {mismatched}", options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 1), SessionTestCase("strict", True, 1)),
    ids=lambda case: case.description,
)
def test_given_scoped_week_start_when_unset_then_the_pinned_default_returns(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / SESSION_RECEIPT).read_text())["steps"][5:10]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    script: str = "; ".join(step["sql"] for step in steps)
    read: sqlbabel.Conversion = sqlbabel.convert(sql=script, options=options)
    assert read.converted
    with duckdb.connect() as connection:
        for statement, step in zip(read.sql.split(";"), steps[::2], strict=True):
            rows: list[tuple] = connection.execute(statement).fetchall()
            assert len(rows) == test_case.expected_rows
            assert [[str(value)] for (value,) in rows] == step["observation"]
    assert not sqlbabel.convert(sql=script.replace("= 3", "= 8"), options=options).converted
    assert not sqlbabel.convert(
        sql=script.split("; ALTER SESSION UNSET")[0], options=options
    ).converted


@pytest.mark.parametrize(
    "test_case",
    (ScriptTestCase("default", False, 2), ScriptTestCase("strict", True, 2)),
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
    template: Row = items["sf.ddl.create-table.create-table-using-template"]
    assert template["outcome"] == "partial" and "case_id" in template
    assert template["source_observation"]["steps"] == [48, 49, 50, 51, 52, 53]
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
    for binding in bindings:
        marker: str = binding["sql"].split()[1]
        bound: sqlbabel.Conversion = sqlbabel.convert(
            sql=binding["sql"],
            options=sqlbabel.ConvertOptions(
                no_config=True,
                strict=test_case.strict,
                bindings={marker: str(binding["parameters"][0])},
            ),
        )
        assert bound.converted
        with duckdb.connect() as connection:
            assert [
                [str(value)] for (value,) in connection.execute(bound.sql).fetchall()
            ] == binding["snowflake"]
        with pytest.raises(sqlbabel.SqlBabelError, match="signed 32-bit integer"):
            sqlbabel.convert(
                sql=binding["sql"],
                options=sqlbabel.ConvertOptions(
                    no_config=True, strict=test_case.strict, bindings={marker: "7; SELECT 9"}
                ),
            )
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
    declared: sqlbabel.Conversion = sqlbabel.convert(
        sql=steps[10]["sql"],
        options=sqlbabel.ConvertOptions(
            strict=test_case.strict,
            no_config=True,
            session={"DATABASE": "products", "SCHEMA": '"ItemList"'},
        ),
    )
    assert declared.converted
    with duckdb.connect() as connection:
        assert [list(row) for row in connection.execute(declared.sql).fetchall()] == steps[10][
            "rows"
        ]
    assert not sqlbabel.convert(sql=steps[10]["sql"], options=options).converted
    implicit: sqlbabel.Conversion = sqlbabel.convert(
        sql=f"{creation}; USE DATABASE PRODUCTS; {steps[1]['sql']}; SELECT CURRENT_SCHEMA(), CURRENT_SCHEMAS()",
        options=options,
    )
    assert implicit.converted
    with duckdb.connect() as connection:
        assert connection.execute(implicit.sql).fetchall() == [
            (steps[7]["rows"][0][1], steps[8]["rows"][0][0])
        ]
    script: str = "; ".join([creation, *(step["sql"] for step in steps[1:12])])
    read: sqlbabel.Conversion = sqlbabel.convert(sql=script, options=options)
    assert read.converted
    with duckdb.connect() as connection:
        commands: list[str] = read.sql.split(";")
        connection.execute(";".join(commands[:6]))
        for offset in (4, 7, 10):
            assert len(steps[offset]["rows"]) == test_case.expected_rows
            connection.execute(commands[offset + 2])
            assert [
                list(row) for row in connection.execute(commands[offset + 3]).fetchall()
            ] == steps[offset]["rows"]
            assert [
                list(row) for row in connection.execute(commands[offset + 4]).fetchall()
            ] == steps[offset + 1]["rows"]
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
        ("UNSET units_a; SELECT GETVARIABLE('UNITS_A'), $UNITS_B", (None, -11)),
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

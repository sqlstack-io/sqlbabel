"""Compare local routine scripts with the recorded values and catalogue changes."""

import json
import os
from pathlib import Path

import duckdb
import pytest

import sqlbabel
from scripts.compatibility._helpers.inputs import script_assessments
from scripts.compatibility.constants import ROUTINE_RECEIPT
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import (
    MetricTestCase,
    ScriptTestCase,
    SessionTestCase,
)


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 4), SessionTestCase("strict", True, 4)),
    ids=lambda case: case.description,
)
def test_given_inline_additions_when_converting_then_only_numeric_macros_run(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    receipt: Row = json.loads((root / ROUTINE_RECEIPT).with_name("inline.json").read_text())
    steps: dict[int, Row] = {step["step"]: step for step in receipt["steps"]}
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    assert len(receipt["forms"]) == test_case.expected_rows
    for define, call in receipt["forms"].values():
        source: str = (steps[define]["sql"] + "; " + steps[call]["sql"]).replace(
            "PRODUCTS.INVENTORY.", ""
        )
        result: sqlbabel.Conversion = sqlbabel.convert(sql=source, options=options)
        assert result.converted and result.sql.startswith("CREATE MACRO")
        assert "HANDLER" not in result.sql and "LANGUAGE" not in result.sql
        with duckdb.connect() as db:
            assert [list(map(str, row)) for row in db.execute(result.sql).fetchall()] == steps[
                call
            ]["rows"]
        alternate: str = (
            source.replace("(4", "(13")
            .replace(" + 3", " + 7")
            .replace(" + 4", " + 7")
            .replace("n+5", "n+7")
            .replace(" + 6", " + 7")
        )
        result = sqlbabel.convert(sql=alternate, options=options)
        assert result.converted
        with duckdb.connect() as db:
            assert db.execute(result.sql).fetchall() == [(20,)]
        for changed in (
            source.replace("+", "-"),
            source.replace("+", "+ 0 +"),
            source.replace("(4", "(NULL"),
            source.replace("(4", "(1000000000"),
        ):
            assert not sqlbabel.convert(sql=changed, options=options).converted
    define, call = receipt["forms"][
        "sf.ddl.create-function.create-function-returns-table.javascript-handler"
    ]
    uncast: str = (
        (steps[define]["sql"] + "; " + steps[call]["sql"])
        .replace("PRODUCTS.INVENTORY.", "")
        .replace("::DOUBLE", "")
    )
    assert not sqlbabel.convert(sql=uncast, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 2), SessionTestCase("strict", True, 2)),
    ids=lambda case: case.description,
)
def test_given_function_tag_when_removed_then_the_next_read_is_null(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / ROUTINE_RECEIPT).read_text())["steps"]
    tagged: str = "; ".join(step["sql"] for step in [steps[0], *steps[12:17]]).replace(
        "PRODUCTS.ORDERS.", ""
    )
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    conversion: sqlbabel.Conversion = sqlbabel.convert(sql=tagged, options=options)
    assert conversion.converted
    with duckdb.connect() as db:
        create, label, assign, read, clear, reread = duckdb.extract_statements(conversion.sql)
        for statement in (create, label, assign):
            db.execute(statement)
        rows: list[tuple[object, ...]] = db.execute(read).fetchall()
        db.execute(clear)
        rows.extend(db.execute(reread).fetchall())
        assert len(rows) == test_case.expected_rows
        assert rows == [tuple(steps[n]["observation"][0]) for n in (14, 16)]
        assert db.execute("SELECT ADD_ONE(7)").fetchone() == (8,)
    for changed in (
        tagged.replace("'LABEL'", "'OTHER'"),
        tagged.replace("'ADD_ONE(NUMBER)'", "'ADD_ONE(DOUBLE)'"),
        tagged.replace("ALTER FUNCTION ADD_ONE", "ALTER FUNCTION OTHER"),
        tagged.replace("'FUNCTION'", "'TABLE'"),
        tagged.replace("'local'", "'local' || 'extra'"),
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (ScriptTestCase("default", False, 12), ScriptTestCase("strict", True, 12)),
    ids=lambda case: case.description,
)
def test_given_routine_receipts_when_converting_then_only_local_scripts_match(
    test_case: ScriptTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    baseline: Row = json.loads(Path("coverage/translation/results-baseline.json").read_text())
    items: dict[str, Row] = script_assessments(
        managed=False, snapshot=root, forms=baseline["forms"]
    )
    steps: list[Row] = json.loads((root / ROUTINE_RECEIPT).read_text())["steps"]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    assert len(items) == 33
    assert (
        sum(item["outcome"] == "partial" for item in items.values()) == test_case.expected_partial
    )
    for form, item in items.items():
        conversion: sqlbabel.Conversion = sqlbabel.convert(sql=item["sql"], options=options)
        assert not conversion.converted and not conversion.sql, form
        assert [d.code for d in conversion.diagnostics] == item["refusals"], form
    scripts: dict[int, list[str]] = {}
    for sequence in ((1, 2, 5, 7, 18, 19, 21), (23, 24), (26, 27, 28), (32, 34, 36, 38)):
        source: str = "; ".join(steps[n - 1]["sql"] for n in sequence).replace(
            "PRODUCTS.ORDERS.", ""
        )
        conversion = sqlbabel.convert(sql=source, options=options)
        assert conversion.converted, source
        scripts[sequence[0]] = conversion.sql.split(";\n")
    functions: str = (
        "SELECT function_name, coalesce(comment, 'user-defined function') FROM duckdb_functions() "
        "WHERE function_name IN ('ADD_ONE', 'NEXT_UNIT', 'DOUBLE_UNITS')"
    )
    with duckdb.connect() as db:
        create, call, assign, clear, rename, renamed, drop = scripts[1]
        db.execute(create)
        assert db.execute(call).fetchall() == [(int(steps[1]["observation"][0][0]), None)]
        for statement, step in ((assign, 6), (clear, 8), (rename, 20)):
            db.execute(statement)
            row: list[str] = steps[step - 1]["observation"]["rows"][0]
            assert db.execute(functions).fetchall() == [(row[0], row[2])]
        assert db.execute(renamed).fetchall() == [(int(steps[18]["observation"][0][0]),)]
        db.execute(drop)
        assert db.execute(functions).fetchall() == steps[21]["observation"]["rows"]
        create, call = scripts[23]
        db.execute(create)
        assert db.execute(call).fetchall() == [(int(r[0]),) for r in steps[23]["observation"]]
        create, call, assign = scripts[26]
        db.execute(create)
        assert db.execute(call).fetchall() == [(float(steps[26]["observation"][0][0]),)]
        db.execute(assign)
        row = steps[28]["observation"]["rows"][0]
        assert db.execute(functions).fetchall() == [(row[0], row[2])]
        for statement, step in zip(scripts[32], (33, 35, 37, 39), strict=True):
            db.execute(statement)
            assert db.execute(
                "SELECT type_name, comment FROM duckdb_types() WHERE type_name = 'UNITS_TYPE'"
            ).fetchall() == [(r[0], r[2]) for r in steps[step - 1]["observation"]["rows"]]
    scalar: str = steps[0]["sql"].replace("PRODUCTS.ORDERS.", "")
    javascript: str = steps[25]["sql"].replace("PRODUCTS.ORDERS.", "")
    table: str = steps[22]["sql"].replace("PRODUCTS.ORDERS.", "")
    for name in ("TrY", "UNNEST", "UNPACK", "ABS", "ZEROIFNULL", "GET_DDL", "TO_TIMESTAMP_NTZ"):
        for sql in (
            scalar.replace("ADD_ONE", name) + f"; SELECT {name}(7)",
            scalar + f"; ALTER FUNCTION ADD_ONE(NUMBER) RENAME TO {name}; SELECT {name}(7)",
            javascript.replace("DOUBLE_UNITS", name) + f"; SELECT {name}(7)",
            table.replace("UNIT_PAIR", name)
            + f"; SELECT UNITS FROM TABLE({name}(7)) ORDER BY UNITS",
        ):
            conversion = sqlbabel.convert(sql=sql, options=options)
            assert not conversion.converted and not conversion.sql, sql
    for sql in (
        scalar.replace("ADD_ONE", "F") + "; SELECT F(7)",
        scalar + "; ALTER FUNCTION ADD_ONE(NUMBER) RENAME TO TRY_LOCAL; SELECT TRY_LOCAL(7)",
    ):
        conversion = sqlbabel.convert(sql=sql, options=options)
        assert conversion.converted, sql
        with duckdb.connect() as db:
            assert db.execute(conversion.sql).fetchall() == [(8,)]
    for sql in (
        scalar + "; ALTER FUNCTION ADD_ONE(NUMBER) SET SECURE",
        scalar + "; DROP FUNCTION ADD_ONE(DOUBLE)",
        scalar + "; SELECT ADD_ONE(6), OTHER(1)",
        scalar + "; ALTER FUNCTION ADD_ONE(NUMBER) RENAME TO F; SELECT ADD_ONE(2)",
        scalar + "; DROP FUNCTION ADD_ONE(NUMBER); SELECT ADD_ONE(2)",
        scalar.replace("N + 1", "N + CURRENT_DATE") + "; SELECT ADD_ONE(2)",
        javascript.replace("return N", "return n") + "; SELECT DOUBLE_UNITS(4)",
        javascript.replace("return N", "return\nN") + "; SELECT DOUBLE_UNITS(4)",
        javascript + "; SELECT DOUBLE_UNITS(NULL)",
        (steps[29]["sql"] + "; " + steps[30]["sql"]).replace("PRODUCTS.ORDERS.", ""),
    ):
        conversion = sqlbabel.convert(sql=sql, options=options)
        assert not conversion.converted and not conversion.sql, sql
    with pytest.raises(InputMismatch, match="strict outcome changed"):
        script_assessments(managed=False, snapshot=root, forms={})


@pytest.mark.parametrize(
    "test_case",
    (MetricTestCase("default", False, 6), MetricTestCase("strict", True, 6)),
    ids=lambda case: case.description,
)
def test_given_local_table_metrics_when_inlined_then_only_declared_projections_run(
    test_case: MetricTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    receipt: Path = root / "convert/snowflake/models/receipts/table_metrics.json"
    steps: list[Row] = json.loads(receipt.read_text())["sessions"][0]["steps"]
    source: str = "; ".join(step["sql"] for step in steps)
    expected: list[str] = [steps[i]["rows"][0][0] for i in (2, 4, 6, 8, 10, 12)]
    changed: str = source.replace("(1,1,-1,NULL)", "(3,1,8,'D')").replace("(2,2), ", "")
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    for sql, values in ((source, expected), (changed, ["1", "1", "20.000000", "3", "3", "3"])):
        result: sqlbabel.Conversion = sqlbabel.convert(sql=sql, options=options)
        assert result.converted, result.diagnostics
        actual: list[str] = []
        with duckdb.connect() as db:
            statements: list[str] = result.sql.split(";\n")
            db.execute(";\n".join(statements[:4]))
            for statement in statements[4:]:
                db.execute(statement)
                actual.extend(str(row[0]) for row in db.fetchall())
        assert len(actual) == test_case.expected_reads
        assert actual == values
    for invalid in (
        source.replace("SELECT SCORE", "SELECT LABEL"),
        source.replace("SELECT LABEL", "SELECT SCORE"),
        source.replace("X <= 0", "X < 0"),
        source.replace("Y NUMBER", "Y VARCHAR"),
        source.replace("(2,2)", "(NULL,2)"),
        source.replace("FROM PRODUCTS.INVENTORY.PARENTS", "FROM PRODUCTS.OTHER.PARENTS"),
        source.replace("NONPOSITIVE(SELECT", "OTHER(SELECT"),
        source.replace("COLUMN2::NUMBER", "COLUMN1::NUMBER"),
        source + "; SELECT * FROM PRODUCTS.INVENTORY.SAMPLES",
    ):
        result = sqlbabel.convert(sql=invalid, options=options)
        assert not result.converted and not result.sql, invalid

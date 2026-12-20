"""Compare local Parquet reads separately from Snowflake's external catalogue effects."""

import json
import os
from pathlib import Path

import duckdb
import pyarrow as pa
import pyarrow.parquet as pq
import pytest

import sqlbabel
from scripts.compatibility._helpers.inputs import external_assessments
from scripts.compatibility.constants import EXTERNAL_RECEIPT, STAGE_RECEIPT
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import (
    CommandTestCase,
    FieldTestCase,
    ReadTestCase,
    SessionTestCase,
    StaleTestCase,
)


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 2), SessionTestCase("strict", True, 2)),
    ids=lambda case: case.description,
)
def test_given_a_stage_tag_when_removed_then_the_lookup_returns_null(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / STAGE_RECEIPT).read_text())["steps"]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    observations: list[list[tuple[str | None]]] = []
    for end in (19, 21):
        sql: str = "; ".join(
            step["sql"].replace("PRODUCTS.INVENTORY.", "") for step in [steps[3], *steps[16:end]]
        )
        result: sqlbabel.Conversion = sqlbabel.convert(sql=sql, options=options)
        assert result.converted
        with duckdb.connect() as db:
            observations.append(db.execute(result.sql).fetchall())
        assert not sqlbabel.convert(
            sql=sql.replace("'INBOX'", "'UNKNOWN'"), options=options
        ).converted
    assert len(observations) == test_case.expected_rows
    assert json.loads(json.dumps(observations)) == [
        steps[18]["observation"],
        steps[20]["observation"],
    ]


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 4), SessionTestCase("strict", True, 4)),
    ids=lambda case: case.description,
)
def test_given_one_bound_file_when_membership_changes_then_only_registered_rows_appear(
    test_case: SessionTestCase, tmp_path: Path
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    receipt: Row = json.loads((root / EXTERNAL_RECEIPT).read_text())
    steps: dict[int, Row] = {s["step"]: s for s in receipt["steps"]}
    path: Path = tmp_path / "one" / "orders.parquet"
    path.parent.mkdir()
    pq.write_table(pa.table(receipt["fixture"]["columns"]), path)
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True,
        strict=test_case.strict,
        bindings={"@TEST_DATA.PUBLIC.LAKE": path.as_posix()},
    )
    sql: str = "; ".join(steps[n]["sql"] for n in (12, 14, 15, 16, 17, 18, 19, 20, 38))
    result: sqlbabel.Conversion = sqlbabel.convert(sql=sql, options=options)
    assert result.converted
    by_type: dict[duckdb.StatementType, list[list[list[str | None]]]] = {}
    with duckdb.connect() as db:
        db.execute("ATTACH ':memory:' AS test_data; CREATE SCHEMA test_data.public")
        for statement in duckdb.extract_statements(result.sql):
            db.execute(statement)
            rows: list[list[str | None]] = json.loads(json.dumps(db.fetchall(), default=str))
            by_type.setdefault(statement.type, []).append(rows)
        assert db.execute("SHOW TABLES FROM test_data.public").fetchall() == []
    reads: list[list[list[str | None]]] = by_type[duckdb.StatementType.SELECT]
    assert len(reads) == test_case.expected_rows
    assert reads == [steps[n]["observation"] for n in (14, 16, 18, 20)]
    added: str = sql.replace(", UNITS INT AS (VALUE:UNITS::INT)", "").replace(
        "; SELECT",
        "; ALTER TABLE TEST_DATA.PUBLIC.ORDERS ADD UNITS INT AS (VALUE:UNITS::INT); SELECT",
        1,
    )
    expanded: sqlbabel.Conversion = sqlbabel.convert(sql=added, options=options)
    assert expanded.converted and expanded.sql == result.sql
    for changed in (
        added.replace("ORDERS ADD UNITS", "OTHER ADD UNITS"),
        added.replace("ADD UNITS", "ADD ID"),
        added.replace("VALUE:UNITS::INT", "VALUE:UNITS::INT + 1"),
        added.replace("REFRESH_ON_CREATE = FALSE", "REFRESH_ON_CREATE = TRUE"),
        sql.replace("one/orders", "two/orders"),
        sql.replace("REMOVE FILES", "ADD FILES"),
        sql.replace("ORDERS REFRESH", "OTHER REFRESH"),
        sql.replace("REFRESH_ON_CREATE = FALSE", "REFRESH_ON_CREATE = TRUE"),
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted

    partition: str = "; ".join(steps[n]["sql"] for n in (27, 29, 30, 31, 32, 33))
    result = sqlbabel.convert(sql=partition, options=options)
    assert result.converted
    with duckdb.connect() as db:
        db.execute("ATTACH ':memory:' AS test_data; CREATE SCHEMA test_data.public")
        by_type.clear()
        for statement in duckdb.extract_statements(result.sql):
            db.execute(statement)
            by_type.setdefault(statement.type, []).append(
                json.loads(json.dumps(db.fetchall(), default=str))
            )
        reads = by_type[duckdb.StatementType.SELECT]
        assert reads == [steps[n]["observation"] for n in (29, 31, 33)]
    for changed in (
        partition.replace("'one'", "'two'"),
        partition.replace("DROP PARTITION LOCATION 'one'", "DROP PARTITION LOCATION 'two'"),
        partition.replace("REGION =", "OTHER ="),
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 1), SessionTestCase("strict", True, 1)),
    ids=lambda case: case.description,
)
def test_given_a_directory_when_copying_a_named_file_then_bytes_and_case_survive(
    test_case: SessionTestCase, tmp_path: Path
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / STAGE_RECEIPT).read_text())["steps"]
    setup: str = (
        "CREATE STAGE inbox DIRECTORY = (ENABLE = TRUE); CREATE TABLE orders (id INT, units INT); "
        "INSERT INTO orders VALUES (7, -3); COPY INTO @inbox/rows FROM orders "
        "FILE_FORMAT = (TYPE = CSV COMPRESSION = NONE) SINGLE = TRUE; "
    )
    sql: str = setup + "; ".join(
        step["sql"].replace("PRODUCTS.INVENTORY.", "") for step in steps[11:14]
    )
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    read: sqlbabel.Conversion = sqlbabel.convert(sql=sql, options=options)
    assert read.converted
    with duckdb.connect(str(tmp_path / "stage.db")) as connection:
        rows: list[tuple] = connection.execute(read.sql).fetchall()
        assert len(rows) == test_case.expected_rows
        assert [[str(a), str(b)] for a, b in rows] == steps[13]["observation"]
        assert connection.execute(
            "SELECT path, content FROM _sqlbabel.stage_local_out"
        ).fetchall() == [("copy.csv", b"7,-3\n")]
    for changed in (
        sql.replace(" DIRECTORY = (ENABLE = TRUE)", ""),
        sql.replace("/copy.csv", "/Copy.csv"),
        sql.replace("/copy.csv", "/other/copy.csv"),
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 2), SessionTestCase("strict", True, 2)),
    ids=lambda case: case.description,
)
def test_given_a_bound_stage_when_reading_metadata_then_only_flat_integer_fields_match(
    test_case: SessionTestCase, tmp_path: Path
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    inference: Row = json.loads(
        (root / "convert/snowflake/sessions/receipts/controls.json").read_text()
    )["inference"]
    file: Path = tmp_path / "orders.parquet"
    pq.write_table(pa.table(inference["fixture"]["columns"]), file)
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict, bindings={"@products.inventory.lake": str(file)}
    )
    read: sqlbabel.Conversion = sqlbabel.convert(sql=inference["sql"], options=options)
    assert read.converted
    with duckdb.connect() as connection:
        rows: list[tuple] = connection.execute(read.sql).fetchall()
        assert len(rows) == test_case.expected_rows
        assert [list(row) for row in rows] == inference["rows"]
        pq.write_table(pa.table({"UNITS": [3], "ID": [8]}), file)
        assert [list(row) for row in connection.execute(read.sql).fetchall()] == inference["rows"][
            ::-1
        ]
        pq.write_table(pa.table({"ID": [7], "NOTES": ["text"]}), file)
        with pytest.raises(duckdb.Error, match="flat, unique integer fields"):
            connection.execute(read.sql).fetchall()


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 1), SessionTestCase("strict", True, 1)),
    ids=lambda case: case.description,
)
def test_given_a_bound_query_when_the_file_changes_then_statements_are_never_executed(
    test_case: SessionTestCase, tmp_path: Path
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    execution: Row = json.loads(
        (root / "convert/snowflake/sessions/receipts/controls.json").read_text()
    )["execution"]
    file: Path = tmp_path / execution["file"]
    file.write_text(execution["text"])
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True,
        strict=test_case.strict,
        bindings={"@products.inventory.local_in": str(file)},
    )
    query: Row = execution["reads"][0]
    read: sqlbabel.Conversion = sqlbabel.convert(sql=query["sql"], options=options)
    assert read.converted
    with duckdb.connect() as connection:
        rows: list[tuple] = connection.execute(read.sql).fetchall()
        assert len(rows) == test_case.expected_rows
        assert [[str(value)] for (value,) in rows] == query["rows"]
        file.write_text("SELECT -47")
        assert connection.execute(read.sql).fetchall() == [(-47,)]
        file.write_text("SELECT 47; SELECT 3")
        with pytest.raises(duckdb.Error, match="single integer SELECT"):
            connection.execute(read.sql).fetchall()


@pytest.mark.parametrize(
    "test_case",
    (
        ReadTestCase("add files", 16, "SELECT ID, UNITS FROM orders ORDER BY ID"),
        ReadTestCase("refresh", 20, "SELECT ID, UNITS FROM orders ORDER BY ID"),
        ReadTestCase("manual partition", 31, "SELECT region, ID FROM parts ORDER BY ID"),
        ReadTestCase("inferred schema", 36, "SELECT ID, UNITS FROM inferred ORDER BY ID"),
    ),
    ids=lambda case: case.description,
)
def test_given_external_tables_when_reading_parquet_then_registered_rows_match(
    test_case: ReadTestCase, tmp_path: Path
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    external_receipt: Row = json.loads((root / EXTERNAL_RECEIPT).read_text())
    path: Path = tmp_path / "orders'2024.parquet"
    pq.write_table(pa.table(external_receipt["fixture"]["columns"]), path)
    observations: dict[int, list[list[str | None]]] = {
        s["step"]: s.get("observation", []) for s in external_receipt["steps"]
    }
    steps: dict[int, str] = {s["step"]: s["sql"] for s in external_receipt["steps"]}
    source: str = {16: steps[12], 20: steps[12], 31: steps[27] + "; " + steps[30], 36: steps[35]}[
        test_case.expected_step
    ]
    config: Path = tmp_path / "sqlbabel.toml"
    config.write_text('[bind]\n"@TEST_DATA.PUBLIC.LAKE" = "missing.parquet"\n')
    conversion: sqlbabel.Conversion = sqlbabel.convert(
        sql=source,
        options=sqlbabel.ConvertOptions(
            config=config, bindings={"@test_data.public.lake": str(path)}
        ),
    )
    assert conversion.converted and not conversion.diagnostics
    warning: str = conversion.report["warnings"][0]
    assert "@TEST_DATA.PUBLIC.LAKE" in warning and str(path) in warning
    with duckdb.connect() as db:
        db.execute(
            "ATTACH ':memory:' AS test_data; CREATE SCHEMA test_data.public; USE test_data.public"
        )
        db.execute(conversion.sql)
        rows: list[tuple[str | None, ...]] = db.execute(
            f"SELECT COLUMNS(*)::VARCHAR FROM ({test_case.query})"
        ).fetchall()
        assert len(rows) == 3
        assert list(map(list, rows)) == observations[test_case.expected_step]
    assert observations[14] == observations[18] == observations[29] == observations[33] == []
    assert observations[5] == [["LAKE", "External Named"]]
    assert observations[7] == [["COPY_STAGE", "External Named"], ["LAKE", "External Named"]]


@pytest.mark.parametrize(
    "test_case",
    (
        FieldTestCase("default", False, "exact field names"),
        FieldTestCase("strict", True, "exact field names"),
    ),
    ids=lambda case: case.description,
)
def test_given_case_sensitive_keys_when_files_change_then_the_view_rejects_aliases(
    test_case: FieldTestCase,
    tmp_path: Path,
) -> None:
    for key, other, expected in (("ID", "id", 7), ("id", "ID", 29)):
        source: str = (
            f"CREATE EXTERNAL TABLE orders (item INT AS (VALUE:{key}::INT)) "
            "LOCATION=@sales_stage FILE_FORMAT=(TYPE=PARQUET)"
        )
        path: Path = tmp_path / "orders.parquet"
        extra: Path = tmp_path / "extra.parquet"
        pq.write_table(pa.table({key: [expected]}), path)
        conversion: sqlbabel.Conversion = sqlbabel.convert(
            sql=source,
            options=sqlbabel.ConvertOptions(
                strict=test_case.strict,
                no_config=True,
                bindings={"@sales_stage": str(tmp_path / "*.parquet")},
            ),
        )
        with duckdb.connect() as db:
            db.execute(conversion.sql)
            assert db.execute("SELECT item FROM orders").fetchall() == [(expected,)]
            for columns in ({other: [11]}, {"ID": [7], "id": [29]}):
                pq.write_table(pa.table(columns), extra)
                with pytest.raises(duckdb.InvalidInputException, match=test_case.expected_error):
                    db.execute("SELECT item FROM orders").fetchall()
                extra.unlink()


@pytest.mark.parametrize(
    "test_case",
    (CommandTestCase("default", False, "SBL0002"), CommandTestCase("strict", True, "SBL0002")),
    ids=lambda case: case.description,
)
def test_given_configured_stage_when_ignoring_config_then_external_read_refuses(
    test_case: CommandTestCase,
    tmp_path: Path,
) -> None:
    config: Path = tmp_path / "sqlbabel.toml"
    config.write_text('[bind]\n"@sales_stage" = "data/sales/*.parquet"\n')
    source: str = (
        "CREATE EXTERNAL TABLE orders (id INT AS (VALUE:ID::INT)) "
        "LOCATION=@sales_stage FILE_FORMAT=(TYPE=PARQUET)"
    )
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        config=config, strict=test_case.strict, bindings={"@other": "b.parquet"}
    )
    conversion: sqlbabel.Conversion = sqlbabel.convert(sql=source, options=options)
    assert conversion.converted and "data/sales/*.parquet" in conversion.sql
    conversion = sqlbabel.convert(
        sql=source,
        options=sqlbabel.ConvertOptions(project=tmp_path, no_config=True, strict=test_case.strict),
    )
    assert not conversion.converted and not conversion.sql
    assert "--bind" in conversion.report["refusals"][0]["help"]
    assert conversion.diagnostics[0].code == test_case.expected_code
    for sql in (
        source + "; DROP TABLE orders",
        source.replace("PARQUET", "CSV"),
        source.replace("@sales_stage", "@unbound"),
    ):
        conversion = sqlbabel.convert(sql=sql, options=options)
        assert not conversion.converted and not conversion.sql


@pytest.mark.parametrize(
    "test_case",
    (CommandTestCase("default", False, "SBL0002"), CommandTestCase("strict", True, "SBL0002")),
    ids=lambda case: case.description,
)
def test_given_external_commands_when_converting_then_no_local_read_replaces_a_remote_effect(
    test_case: CommandTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    external_receipt: Row = json.loads((root / EXTERNAL_RECEIPT).read_text())
    steps: dict[int, Row] = {s["step"]: s for s in external_receipt["steps"]}
    baseline: Row = json.loads(Path("coverage/translation/results-baseline.json").read_text())
    assessments: dict[str, Row] = external_assessments(snapshot=root, forms=baseline["forms"])
    assert len(assessments) == 15
    expected: dict[int, str] = dict.fromkeys((12, 27, 35), "measured_read")
    for form, item in assessments.items():
        command: Row = steps[item["step"]]
        assert command["form"] == form
        assert item["outcome"] == expected.get(item["step"], "refused")
        assert command["reason"] and command["observed_at"]
        assert all("observation" in steps[i] for i in command["observed_at"])
        with pytest.raises(duckdb.ParserException):
            duckdb.extract_statements(command["sql"])
        conversion: sqlbabel.Conversion = sqlbabel.convert(
            sql=command["sql"],
            options=sqlbabel.ConvertOptions(strict=test_case.strict, no_config=True),
        )
        assert not conversion.converted and not conversion.sql, form
        assert (
            [d.code for d in conversion.diagnostics]
            == item["command_refusals"]
            == [test_case.expected_code]
        )


@pytest.mark.parametrize(
    "test_case",
    (
        StaleTestCase("strict result", "matching", "strict outcome changed"),
        StaleTestCase("strict refusal", "refused", "strict outcome changed"),
    ),
    ids=lambda case: case.description,
)
def test_given_external_evidence_when_inputs_change_then_report_rejects_stale_counts(
    test_case: StaleTestCase, tmp_path: Path
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    forms: dict[str, str] = {
        "sf.ddl.create-stage.create-stage-externalstageparams-directorytableparams": test_case.outcome
    }
    with pytest.raises(InputMismatch, match=test_case.expected_message):
        external_assessments(snapshot=root, forms=forms)
    path: Path = tmp_path / EXTERNAL_RECEIPT
    path.parent.mkdir(parents=True)
    path.write_text("{}")
    with pytest.raises(InputMismatch, match="reviewed receipt"):
        external_assessments(snapshot=tmp_path, forms=forms)

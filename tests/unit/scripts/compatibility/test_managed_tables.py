"""Check local snapshots against the downstream-only leaf recording."""

import json
import os
from pathlib import Path

import duckdb
import pytest

import sqlbabel
from scripts.compatibility._helpers.inputs import lifecycle_observations, script_assessments
from scripts.compatibility.constants import (
    LIFECYCLE_RECEIPT,
    MANAGED_RECEIPT,
    RELATION_RECEIPT,
    RESTORE_RECEIPT,
    SCOPED_RECEIPT,
    TEMPLATE_RECEIPT,
)
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import (
    CommandTestCase,
    ReadTestCase,
    ScriptTestCase,
    SessionTestCase,
    WriterTestCase,
)


@pytest.mark.parametrize(
    "test_case",
    (
        WriterTestCase(
            "current dataset", "bigquery", "FROM `%s.%s.ORDERS`", "INFORMATION_SCHEMA.TABLES"
        ),
        WriterTestCase(
            "current schema", "databricks", "current_schema()", "information_schema.tables"
        ),
        WriterTestCase("current database", "clickhouse", "currentDatabase()", "system.tables"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_view_when_listing_objects_then_the_writer_keeps_setup_and_reads_the_catalogue(
    test_case: WriterTestCase,
) -> None:
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, target=test_case.target
    )
    source: str = """CREATE TABLE orders(k INT NOT NULL PRIMARY KEY,v INT COMMENT 'units');
        INSERT INTO orders VALUES (1,2),(3,4);
        CREATE VIEW items AS SELECT k,v FROM orders;
        SHOW OBJECTS ->> SELECT "name","kind" FROM $1
        WHERE "name" IN ('ORDERS','ITEMS') ORDER BY "name";"""
    result: sqlbabel.Conversion = sqlbabel.convert(sql=source, options=options)
    assert result.converted and len(result.setup) == 3
    assert test_case.expected_state in result.sql
    assert test_case.other in "\n".join((*result.setup, result.sql))
    assert "ITEMS" in result.sql and "ORDERS" in result.sql
    assert not sqlbabel.convert(sql=source.replace("'ITEMS'", "'OTHER'"), options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 2), SessionTestCase("strict", True, 2)),
    ids=lambda case: case.description,
)
def test_given_named_keys_when_rows_repeat_then_only_metadata_records_the_key(
    test_case: SessionTestCase,
) -> None:
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    source: str = """CREATE TABLE stock (sku INT, amount INT, CONSTRAINT stock_key PRIMARY KEY (sku));
        INSERT INTO stock VALUES (2, 8);
        INSERT INTO stock VALUES (2, -3);
        ALTER TABLE stock DROP CONSTRAINT stock_key;
        ALTER TABLE stock ADD COLUMN bin_id INT CONSTRAINT bin_key UNIQUE;
        UPDATE stock SET bin_id = 7 WHERE sku = 2"""
    result: sqlbabel.Conversion = sqlbabel.convert(sql=source, options=options)
    assert result.converted and "informational" in result.notes[0]
    with duckdb.connect() as db:
        db.execute(result.sql)
        rows: list[tuple] = db.execute("SELECT * FROM stock ORDER BY amount").fetchall()
        assert len(rows) == test_case.expected_rows
        assert rows == [(2, -3, 7), (2, 8, 7)]
        assert db.execute("SELECT * FROM _sqlbabel.declared_keys").fetchall() == [
            ("STOCK", "BIN_KEY", "BIN_ID", "UNIQUE", "NO")
        ]
    for changed in (
        source.replace("KEY (sku)", "KEY (missing)"),
        source.replace("DROP CONSTRAINT stock_key", "DROP CONSTRAINT other"),
        source.replace("ADD COLUMN bin_id", "ADD COLUMN sku"),
        source.replace("CREATE TABLE", "CREATE HYBRID TABLE"),
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 3), SessionTestCase("strict", True, 3)),
    ids=lambda case: case.description,
)
def test_given_inline_template_when_loading_then_column_order_and_nullability_survive(
    test_case: SessionTestCase,
) -> None:
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    source: str = """CREATE TABLE stock USING TEMPLATE '[
        {"COLUMN_NAME":"SKU","TYPE":"NUMBER(38, 0)","NULLABLE":false},
        {"COLUMN_NAME":"AMOUNT","TYPE":"NUMBER(38, 0)","NULLABLE":true}]';
        INSERT INTO stock VALUES (2, 8), (1, 7), (2, -3);
        SELECT sku, amount FROM stock ORDER BY sku, amount"""
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / TEMPLATE_RECEIPT).read_text())["steps"]
    commands: list[str] = [step["sql"].replace("PRODUCTS.INVENTORY.", "") for step in steps]
    for script in (source, "; ".join(commands[:3])):
        result: sqlbabel.Conversion = sqlbabel.convert(sql=script, options=options)
        assert result.converted and "supplied template" in result.notes[0]
        with duckdb.connect() as db:
            rows: list[tuple] = db.execute(result.sql).fetchall()
            assert len(rows) == test_case.expected_rows
            assert [field[0] for field in db.description] == steps[2]["columns"]
            assert [[str(key), str(value)] for key, value in rows] == steps[2]["rows"]
            db.execute(commands[3])
            updated: list[tuple] = db.execute(commands[4]).fetchall()
            assert [field[0] for field in db.description] == steps[4]["columns"]
            assert updated == [*rows, (4, None)]
            assert steps[4]["rows"] == [*steps[2]["rows"], ["4", None]]
            assert [
                [name, kind.replace("DECIMAL", "NUMBER"), nullable[0]]
                for name, kind, nullable, *_ in db.execute(commands[5]).fetchall()
            ] == steps[5]["rows"]
            with pytest.raises(duckdb.ConstraintException):
                db.execute("INSERT INTO stock VALUES (NULL, 9)")
    for changed in (
        source.replace("AMOUNT", "SKU"),
        source.replace("AMOUNT", "amount"),
        source.replace("38, 0", "38, 2"),
        source.replace('"NULLABLE":false', '"NULLABLE":true,"NULLABLE":false'),
        source.replace('"NULLABLE":true', '"DEFAULT":4'),
        source.replace("INTO stock", "INTO other"),
        source.replace("ORDER BY sku, amount", "ORDER BY sku"),
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 2), SessionTestCase("strict", True, 2)),
    ids=lambda case: case.description,
)
def test_given_new_relations_when_resetting_schedules_then_rows_stay_visible(
    test_case: SessionTestCase,
) -> None:
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / RELATION_RECEIPT).read_text())["steps"]
    reset: str = "; ".join(steps[n]["sql"] for n in (0, 1, 2, 22, 23, 3)).replace(
        "PRODUCTS.INVENTORY.", ""
    )
    result: sqlbabel.Conversion = sqlbabel.convert(sql=reset, options=options)
    assert result.converted and "omits the two schedule resets" in result.notes[0]
    with duckdb.connect() as db:
        rows: list[tuple] = db.execute(result.sql).fetchall()
        assert len(rows) == test_case.expected_rows
        assert [list(map(str, row)) for row in rows] == steps[3]["observation"]
    for changed in (
        reset.replace("VIEW ITEMS UNSET", "VIEW OTHER UNSET"),
        reset.replace("UNSET", "SET"),
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 12), SessionTestCase("strict", True, 12)),
    ids=lambda case: case.description,
)
def test_given_isolated_scripts_when_reading_then_the_scoped_results_match(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    links: dict[str, Row] = lifecycle_observations(root)
    template: Row = links["sf.ddl.create-table.create-table-using-template"]
    assert template["outcome"] == "partial"
    assert template["source_observation"]["steps"] == [48, 49, 50, 51, 52, 53]
    packet: Row = json.loads((root / SCOPED_RECEIPT).read_text())
    assert len(packet["forms"]) == 14
    refused: set[str] = {
        "sf.ddl.show-primary-keys",
        "sf.ddl.show-tables",
        "sf.ddl.show-dynamic-tables",
        "sf.ddl.alter-dynamic-table.suspend-resume",
        "sf.ddl.alter-dynamic-table.set",
    }
    for form in refused:
        assert links[form]["outcome"] == "refused"
    for form in packet["forms"].keys() - refused:
        assert links[form]["outcome"] == "partial"
    for form, positions in packet["forms"].items():
        assert links[form]["source_observation"]["steps"] == positions
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    reads: int = 0
    read_steps: tuple[tuple[int, ...], ...] = (
        (4, 5, 6, 8, 10, 11),
        (16, 23),
        (35,),
        (43, 46, 47),
    )
    live_steps: tuple[tuple[int, ...], ...] = (
        (1, 2, 3, 4, 5, 6, 8, 10, 11),
        (12, 13, 14, 16, 21, 22, 23),
        tuple(range(26, 36)),
        tuple(range(36, 48)),
    )
    for script, positions, selected in zip(packet["scripts"], read_steps, live_steps, strict=True):
        steps: list[Row] = script["steps"]
        by_step: dict[int, Row] = {step["step"]: step for step in steps}
        sql: str = "; ".join(by_step[i]["sql"] for i in selected)
        sql = sql.replace(" IN SCHEMA PRODUCTS.INVENTORY", "").replace("PRODUCTS.INVENTORY.", "")
        result: sqlbabel.Conversion = sqlbabel.convert(
            sql=sql.replace('"fixture_compute"', "ANALYTICS"), options=options
        )
        assert result.converted, result.diagnostics
        expected: list[Row] = [by_step[position] for position in positions]
        observed: dict[duckdb.StatementType, list[tuple]] = {}
        with duckdb.connect() as db:
            for statement in duckdb.extract_statements(result.sql):
                db.execute(statement)
                columns: list[str] = [field[0] for field in db.description]
                observed.setdefault(statement.type, []).append((columns, db.fetchall()))
        for (names, rows), step in zip(
            observed[duckdb.StatementType.SELECT], expected, strict=True
        ):
            reads += 1
            assert names == step["columns"]
            for row, recorded in zip(rows, step["rows"], strict=True):
                for value, cell in zip(row, recorded, strict=True):
                    assert (value is None) == (cell is None) and str(value) == str(cell)
    assert reads == test_case.expected_rows


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 5), SessionTestCase("strict", True, 5)),
    ids=lambda case: case.description,
)
def test_given_new_relations_when_projecting_metadata_then_only_bound_objects_are_visible(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / RELATION_RECEIPT).read_text())["steps"]
    setup: str = "; ".join(step["sql"] for step in steps[:3]).replace("PRODUCTS.INVENTORY.", "")
    description: str = ' ->> SELECT "name", "type", "comment" FROM $1 ORDER BY "name"'
    reads: tuple[str, ...] = (
        "DESC TABLE ORDERS" + description,
        "DESC VIEW ITEMS" + description,
        'SHOW COLUMNS IN TABLE ORDERS ->> SELECT "table_name", "column_name", "comment" FROM $1 ORDER BY "column_name"',
        'SHOW PRIMARY KEYS IN TABLE ORDERS ->> SELECT "table_name", "column_name" FROM $1',
        'SHOW OBJECTS ->> SELECT "name", "kind" FROM $1 WHERE "name" IN (\'ORDERS\', \'ITEMS\') ORDER BY "name"',
        'SHOW TABLES ->> SELECT "name", "kind", "rows" FROM $1 WHERE "name" = \'ORDERS\'',
        'SHOW VIEWS ->> SELECT "name", "is_secure", "is_materialized" FROM $1 WHERE "name" = \'ITEMS\'',
    )
    source: str = "; ".join((setup, *reads))
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    result: sqlbabel.Conversion = sqlbabel.convert(sql=source, options=options)
    assert not result.converted and "SHOW PRIMARY KEYS" in str(result.report["refusals"])
    selected: list[int] = [0, 1, 2, 4, 6]
    source = "; ".join((setup, *(reads[i] for i in selected)))
    result = sqlbabel.convert(sql=source, options=options)
    assert result.converted and "informational primary key" in result.notes[0]
    with duckdb.connect() as db:
        statements: list[duckdb.Statement] = duckdb.extract_statements(result.sql)
        assert len(statements) == 4 + test_case.expected_rows
        for statement in statements[:4]:
            db.execute(statement)
        for statement, index, fields in zip(
            statements[4:],
            selected,
            ((0, 1, 4), (0, 1, 4), (0, 1, 4), (0, 1), (0, 1, 2)),
            strict=True,
        ):
            observation: Row = steps[4 + index]["observation"]
            db.execute(statement)
            assert [column[0] for column in db.description] == [
                observation["columns"][i] for i in fields
            ]
            for actual, row in zip(db.fetchall(), observation["rows"], strict=True):
                assert list(actual) == [row[i] for i in fields]
        db.execute("DROP VIEW ITEMS")
        assert db.execute(statements[-1]).fetchall() == []
        assert db.execute(statements[7]).fetchall() == [("ORDERS", "TABLE")]
    for changed in (
        source.replace("DESC VIEW ITEMS", "DESC VIEW ORDERS"),
        setup + "; " + reads[3].replace("KEYS IN TABLE ORDERS", "KEYS IN TABLE ITEMS"),
        source.replace("'ITEMS'", "'OTHER'"),
        source.replace('"kind"', '"owner"'),
        source.replace("$1", "$2"),
        source + "; SHOW OBJECTS",
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 2), SessionTestCase("strict", True, 2)),
    ids=lambda case: case.description,
)
def test_given_downstream_metadata_when_projected_then_only_live_columns_convert(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / MANAGED_RECEIPT).read_text())["steps"]
    status: str = (
        'SHOW DYNAMIC TABLES ->> SELECT "name", "target_lag", "refresh_mode", '
        '"scheduling_state" FROM $1 WHERE "name" = \'TOTALS\''
    )
    columns: str = ' ->> SELECT "name", "type", "comment" FROM $1 ORDER BY "name"'
    source: str = "; ".join(
        (
            steps[0]["sql"],
            steps[1]["sql"],
            steps[2]["sql"],
            status,
            steps[4]["sql"] + columns,
            steps[14]["sql"],
            status,
            steps[16]["sql"],
            status,
            steps[18]["sql"],
            steps[25]["sql"],
            steps[26]["sql"] + columns,
            steps[27]["sql"],
            status.replace("TOTALS", "QUANTITIES"),
        )
    ).replace("PRODUCTS.ORDERS.", "")
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    result: sqlbabel.Conversion = sqlbabel.convert(sql=source, options=options)
    assert not result.converted and "SHOW DYNAMIC TABLES" in str(result.report["refusals"])
    live: str = "; ".join(
        (
            steps[0]["sql"],
            steps[1]["sql"],
            steps[2]["sql"],
            steps[4]["sql"] + columns,
            steps[18]["sql"],
            steps[25]["sql"],
            steps[26]["sql"] + columns,
        )
    ).replace("PRODUCTS.ORDERS.", "")
    result = sqlbabel.convert(sql=live, options=options)
    assert result.converted and "No background scheduler" in result.notes[0]
    with duckdb.connect() as db:
        observations: dict[duckdb.StatementType, list[object]] = {}
        for statement in duckdb.extract_statements(result.sql):
            db.execute(statement)
            observations.setdefault(statement.type, []).append([list(row) for row in db.fetchall()])
        reads: list[object] = observations[duckdb.StatementType.SELECT]
        assert len(reads) == test_case.expected_rows
        assert reads[0] == steps[4]["observation"]["rows"]
        assert reads[1] == steps[26]["observation"]["rows"]
    for changed in (
        source.replace("TOTALS RESUME", "OTHER RESUME"),
        source.replace("TOTALS RESUME", "TOTALS REFRESH"),
        source.replace("'QUANTITIES'", "'TOTALS'"),
        source.replace("SET TARGET_LAG = DOWNSTREAM", "SET TARGET_LAG = '5 minutes'"),
        source.replace('"scheduling_state"', '"warehouse"'),
        source.replace(status, "SHOW DYNAMIC TABLES"),
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted
    folded: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, session={"QUOTED_IDENTIFIERS_IGNORE_CASE": "TRUE"}
    )
    assert not sqlbabel.convert(sql=source, options=folded).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 2), SessionTestCase("strict", True, 2)),
    ids=lambda case: case.description,
)
def test_given_retention_when_undropping_then_the_last_refresh_survives(
    test_case: SessionTestCase,
) -> None:
    source: str = (
        "CREATE TRANSIENT TABLE INPUTS (ID INT, N INT); INSERT INTO INPUTS VALUES (4, 3); "
        "CREATE OR ALTER TRANSIENT DYNAMIC TABLE TOTALS (ID INT, N INT) TARGET_LAG = DOWNSTREAM "
        "WAREHOUSE = ANALYTICS REFRESH_MODE = FULL INITIALIZE = ON_CREATE DATA_RETENTION_TIME_IN_DAYS = 1 "
        "AS SELECT ID, N + 5 AS N FROM INPUTS; INSERT INTO INPUTS VALUES (1, 9); "
        "ALTER DYNAMIC TABLE TOTALS UNSET INITIALIZATION_WAREHOUSE; ALTER DYNAMIC TABLE TOTALS REFRESH; "
        "INSERT INTO INPUTS VALUES (6, 18); DROP DYNAMIC TABLE TOTALS; UNDROP DYNAMIC TABLE TOTALS; "
        "SELECT ID, N FROM TOTALS ORDER BY ID"
    )
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    result: sqlbabel.Conversion = sqlbabel.convert(sql=source, options=options)
    assert result.converted and "retention policy" in result.notes[0]
    with duckdb.connect() as db:
        rows: list[tuple] = db.execute(result.sql).fetchall()
        assert len(rows) == test_case.expected_rows
        assert rows == [(1, 14), (4, 8)]
        assert db.execute("SELECT count(*) FROM inputs").fetchone() == (3,)
    for changed in (
        source.replace("TOTALS (ID INT, N INT)", "TOTALS (N INT, ID INT)"),
        source.replace("DATA_RETENTION_TIME_IN_DAYS = 1", ""),
        source.replace("DAYS = 1", "DAYS = 0"),
        source.replace("TABLE TOTALS REFRESH", "TABLE OTHER REFRESH"),
        source.replace("UNDROP DYNAMIC TABLE TOTALS", "UNDROP DYNAMIC TABLE OTHER"),
        source + "; SHOW DYNAMIC TABLES",
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 3), SessionTestCase("strict", True, 3)),
    ids=lambda case: case.description,
)
def test_given_swapped_snapshots_when_refreshing_then_the_original_follows_its_new_name(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / MANAGED_RECEIPT).read_text())["steps"]
    setup: str = "; ".join(step["sql"] for step in steps[:3]).replace("PRODUCTS.ORDERS.", "")
    source: str = (
        setup
        + "; CREATE TRANSIENT DYNAMIC TABLE SAVED CLONE TOTALS TARGET_LAG = DOWNSTREAM WAREHOUSE = ANALYTICS; "
        "INSERT INTO BASE_UNITS VALUES (4, 30); ALTER DYNAMIC TABLE TOTALS REFRESH; "
        "ALTER DYNAMIC TABLE TOTALS SWAP WITH SAVED; "
        "SELECT ID, UNITS FROM SAVED ORDER BY ID; "
        "INSERT INTO BASE_UNITS VALUES (6, 50); ALTER DYNAMIC TABLE SAVED REFRESH; "
        "SELECT ID, UNITS FROM TOTALS ORDER BY ID; CREATE TAG LABEL; "
        "ALTER DYNAMIC TABLE SAVED SET TAG LABEL = 'refreshed'; "
        "SELECT SYSTEM$GET_TAG('LABEL', 'SAVED', 'TABLE')"
    )
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    result: sqlbabel.Conversion = sqlbabel.convert(sql=source, options=options)
    assert result.converted, result.diagnostics
    assert "direct tag" in result.notes[0] and "atomically" in result.notes[1]
    with duckdb.connect() as db:
        observations: dict[duckdb.StatementType, list[object]] = {}
        for statement in duckdb.extract_statements(result.sql):
            db.execute(statement)
            observations.setdefault(statement.type, []).append(db.fetchall())
        reads: list[object] = observations[duckdb.StatementType.SELECT]
        assert len(reads) == test_case.expected_rows
        assert reads == [[(1, 5), (2, 11), (4, 32)], [(1, 5), (2, 11)], [("refreshed",)]]
        assert db.execute("SELECT * FROM SAVED ORDER BY ID").fetchall() == [
            (1, 5),
            (2, 11),
            (4, 32),
            (6, 52),
        ]
    for changed in (
        source.replace("SWAP WITH SAVED", "SWAP WITH BASE_UNITS"),
        source.replace("SAVED REFRESH", "TOTALS REFRESH"),
        source.replace("SAVED", "_SQLBABEL_SWAP"),
        source.replace("'SAVED'", "'TOTALS'"),
        source.replace("'LABEL'", "'OTHER'"),
        source.replace("'TABLE'", "'COLUMN'"),
        source + "; DROP DYNAMIC TABLE SAVED",
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 9), SessionTestCase("strict", True, 9)),
    ids=lambda case: case.description,
)
def test_given_immutable_projections_when_swapping_then_the_definition_moves_with_its_rows(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    packet: Row = json.loads((root / MANAGED_RECEIPT).with_name("projections.json").read_text())
    steps: dict[int, Row] = {s["step"]: s for s in packet["steps"]}
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    snapshots: tuple[int, ...] = (6, 7, *range(25, 32), *range(36, 45))
    iceberg: tuple[int, ...] = (7, 48, 49, 50, 51)
    scripts: list[str] = []
    reads: list[object] = []
    for sequence in (snapshots, iceberg):
        source: str = "; ".join(steps[n]["sql"] for n in sequence).replace(
            "PRODUCTS.INVENTORY.", ""
        )
        scripts.append(source)
        result: sqlbabel.Conversion = sqlbabel.convert(sql=source, options=options)
        assert result.converted and "immutable rows" in result.notes[0]
        with duckdb.connect() as db:
            observations: dict[duckdb.StatementType, list[object]] = {}
            for statement in duckdb.extract_statements(result.sql):
                db.execute(statement)
                observations.setdefault(statement.type, []).append(
                    [list(map(str, row)) for row in db.fetchall()]
                )
            reads.extend(observations[duckdb.StatementType.SELECT])
    assert len(reads) == test_case.expected_rows
    assert reads == [steps[n]["rows"] for n in (27, 28, 30, 31, 38, 40, 44, 49, 51)]
    assert steps[53]["rows"] == steps[49]["rows"] != steps[27]["rows"]
    changed_definition: str = "; ".join(steps[n]["sql"] for n in (6, *iceberg, 52, 53)).replace(
        "PRODUCTS.INVENTORY.", ""
    )
    for changed in (
        changed_definition,
        scripts[0].replace("SWAP WITH OTHER", "SWAP WITH SAMPLES"),
        scripts[0].replace("'TOTALS'", "'OTHER'"),
        scripts[0].replace("UNDROP DYNAMIC TABLE OTHER", "UNDROP DYNAMIC TABLE TOTALS"),
        scripts[0].replace("DATA_RETENTION_TIME_IN_DAYS = 1", "DATA_RETENTION_TIME_IN_DAYS = 0"),
        scripts[0].replace("ALTER DYNAMIC TABLE TOTALS SWAP WITH OTHER; ", ""),
        scripts[1].replace("CLONE CUBES", "CLONE PARENTS"),
        scripts[1].replace("'SNOWFLAKE_MANAGED'", "'OTHER'"),
        scripts[1].replace("SELECT ID, PART FROM PARENTS", "SELECT PART, ID FROM PARENTS"),
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 4), SessionTestCase("strict", True, 4)),
    ids=lambda case: case.description,
)
def test_given_local_relations_when_reading_tags_then_each_value_belongs_to_its_object(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / RELATION_RECEIPT).read_text())["steps"]
    source: str = "; ".join(step["sql"] for step in [*steps[:4], *steps[11:18]]).replace(
        "PRODUCTS.INVENTORY.", ""
    )
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    result: sqlbabel.Conversion = sqlbabel.convert(sql=source, options=options)
    assert result.converted
    assert "informational primary key is omitted" in result.notes[0]
    with duckdb.connect() as db:
        statements: list[duckdb.Statement] = duckdb.extract_statements(result.sql)
        observations: dict[duckdb.StatementType, list[object]] = {}
        for statement in statements:
            db.execute(statement)
            observations.setdefault(statement.type, []).append(
                json.loads(json.dumps(db.fetchall(), default=str))
            )
        assert len(observations[duckdb.StatementType.SELECT]) == test_case.expected_rows
        assert observations[duckdb.StatementType.SELECT] == [
            steps[n]["observation"] for n in (3, 13, 15, 17)
        ]
        assert db.execute("SELECT * FROM items ORDER BY id").fetchall() == [(1, 3), (2, 9)]
    for changed in (
        source.replace("'ORDERS.ID'", "'ORDERS.UNITS'"),
        source.replace("ALTER VIEW ITEMS", "ALTER VIEW ORDERS"),
        source.replace("'ITEMS', 'TABLE'", "'ITEMS', 'COLUMN'"),
        source.replace("'LABEL'", "'OTHER'"),
        source.replace("(2, 9)", "(01, 9)"),
        source.replace("'local'", "'local' || 'extra'"),
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 1), SessionTestCase("strict", True, 1)),
    ids=lambda case: case.description,
)
def test_given_constant_mask_when_reading_then_the_protected_value_never_reaches_duckdb(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / RELATION_RECEIPT).read_text())["steps"]
    source: str = "; ".join(step["sql"] for step in steps[18:22])
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    result: sqlbabel.Conversion = sqlbabel.convert(sql=source, options=options)
    assert result.converted and "final masked read" in result.notes[0]
    with duckdb.connect() as db:
        rows: list[tuple] = db.execute(result.sql).fetchall()
        assert len(rows) == test_case.expected_rows
        assert [list(map(str, row)) for row in rows] == steps[21]["observation"]
        alternate: str = source.replace("-> 0", "-> 43").replace("(1, 7)", "(31, 678901)")
        masked: sqlbabel.Conversion = sqlbabel.convert(sql=alternate, options=options)
        assert masked.converted and "678901" not in masked.sql
        assert db.execute(masked.sql).fetchall() == [(31, 43)]
        assert not db.execute("SHOW TABLES").fetchall()
    for changed in (
        source.replace("-> 0", "-> N"),
        source.replace("MASK_UNITS)", "OTHER)"),
        source.replace("INVENTORY.MASK_UNITS)", "OTHER.MASK_UNITS)"),
        source.replace("SELECT ID, UNITS", "SELECT UNITS, ID"),
        source.replace("(1, 7)", "(1, 7 / 0)"),
        source + "; SELECT * FROM PRODUCTS.INVENTORY.MASKED",
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (CommandTestCase("default", False, "SBL0002"), CommandTestCase("strict", True, "SBL0002")),
    ids=lambda case: case.description,
)
def test_given_lifecycle_observations_when_converting_then_standalone_commands_are_refused(
    test_case: CommandTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    packet: Row = json.loads((root / LIFECYCLE_RECEIPT).read_text())
    steps: list[Row] = packet["steps"]
    assert steps[1]["rows"] == [["0"]] and steps[2]["errno"] == 3005
    assert [steps[i]["rows"] for i in (5, 7, 10, 12)] == [
        [["SAMPLES", "NEVER_EXPIRE"]],
        [],
        [["TOTALS", "NEVER_EXPIRE"]],
        [],
    ]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    statements: list[str] = packet["plan"]["definitions"] + [
        steps[i]["sql"] for i in (2, 4, 6, 9, 11)
    ]
    restores: Row = json.loads((root / RESTORE_RECEIPT).read_text())
    steps = restores["steps"]
    assert [step["errno"] for step in steps[:2]] == [904, 2003]
    assert steps[9]["rows"] == [["EXAMPLE_RUN", "unit", "box"]]
    assert steps[10]["rows"] == [["EXAMPLE_RUN", "quantity", "0", "7.5"]]
    assert [steps[i]["rows"] for i in (21, 26, 31, 37)] == [[["ID", "NUMBER(38,0)"]]] * 4
    statements.extend(steps[positions[0] - 1]["sql"] for positions in restores["forms"].values())
    for sql in statements:
        conversion: sqlbabel.Conversion = sqlbabel.convert(sql=sql, options=options)
        assert not conversion.converted and not conversion.sql, sql
        assert [d.code for d in conversion.diagnostics] == [test_case.expected_code], sql


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 5), SessionTestCase("strict", True, 5)),
    ids=lambda case: case.description,
)
def test_given_empty_tables_when_binding_a_false_policy_then_only_its_references_change(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / LIFECYCLE_RECEIPT).read_text())["steps"]
    source: str = "; ".join(step["sql"] for step in [*steps[:2], *steps[3:]])
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    result: sqlbabel.Conversion = sqlbabel.convert(sql=source, options=options)
    assert result.converted, result.diagnostics
    assert "references only" in result.notes[0]
    with duckdb.connect() as db:
        observations: dict[duckdb.StatementType, list[object]] = {}
        for statement in duckdb.extract_statements(result.sql):
            db.execute(statement)
            observations.setdefault(statement.type, []).append(
                [list(map(str, row)) for row in db.fetchall()]
            )
        reads: list[object] = observations[duckdb.StatementType.SELECT]
        assert len(reads) == test_case.expected_rows
        assert reads == [steps[n]["rows"] for n in (1, 5, 7, 10, 12)]
        assert db.execute("SELECT * FROM samples UNION ALL SELECT * FROM totals").fetchall() == []
    for changed in (
        source.replace("-> FALSE", "-> TRUE"),
        source.replace("ON (ID)", "ON (OTHER)"),
        source.replace("PRODUCTS.INFORMATION_SCHEMA", "OTHER.INFORMATION_SCHEMA"),
        source.replace("'PRODUCTS.INVENTORY.NEVER_EXPIRE'", "'PRODUCTS.OTHER.NEVER_EXPIRE'"),
        source.replace("SAMPLES DROP", "TOTALS DROP"),
        source.replace(
            "DYNAMIC TABLE PRODUCTS.INVENTORY.TOTALS ADD", "TABLE PRODUCTS.INVENTORY.TOTALS ADD"
        ),
        source.replace("DOWNSTREAM", "'5 minutes'"),
        source + "; INSERT INTO PRODUCTS.INVENTORY.SAMPLES VALUES (1)",
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (ScriptTestCase("default", False, 8), ScriptTestCase("strict", True, 8)),
    ids=lambda case: case.description,
)
def test_given_downstream_leaf_when_refreshing_then_only_the_leaf_changes(
    test_case: ScriptTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    baseline: Row = json.loads(Path("coverage/translation/results-baseline.json").read_text())
    items: dict[str, Row] = script_assessments(snapshot=root, forms=baseline["forms"], managed=True)
    steps: list[Row] = json.loads((root / MANAGED_RECEIPT).read_text())["steps"]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    assert len(items) == 32
    receipt: Path = root / "convert/snowflake/models/receipts/numeric_snapshot.json"
    history: list[Row] = json.loads(receipt.read_text())["sessions"][0]["steps"]
    current, historical = history[-2:]
    assert current["rows"] != historical["rows"]
    version: sqlbabel.Conversion = sqlbabel.convert(sql=historical["sql"], options=options)
    assert not version.converted and not version.sql
    assert [d.code for d in version.diagnostics] == historical["refusals"]
    assert (
        sum(item["outcome"] == "partial" for item in items.values()) == test_case.expected_partial
    )
    for form, item in items.items():
        conversion: sqlbabel.Conversion = sqlbabel.convert(sql=item["sql"], options=options)
        assert not conversion.converted and not conversion.sql, form
        assert [d.code for d in conversion.diagnostics] == item["refusals"], form
    sequence: tuple[int, ...] = (1, 2, 3, 6, 7, 8, 9, 10, 11, 13, 19, 20, 21, 23, 24, 26, 30)
    source: str = "; ".join(steps[n - 1]["sql"] for n in sequence).replace("PRODUCTS.ORDERS.", "")
    conversion = sqlbabel.convert(sql=source, options=options)
    assert conversion.converted, conversion.diagnostics
    with duckdb.connect() as db:
        commands: dict[int, str] = dict(zip(sequence, conversion.sql.split(";\n"), strict=True))
        db.execute(commands[1])
        db.execute(commands[2])
        for write, read in ((3, 6), (7, 8), (9, 10)):
            db.execute(commands[write])
            assert db.execute(commands[read]).fetchall() == [
                tuple(map(int, r)) for r in steps[read - 1]["observation"]
            ]
        for n in (11, 13):
            db.execute(commands[n])
            assert db.execute(
                "SELECT coalesce(comment, '') FROM duckdb_tables() WHERE table_name='TOTALS'"
            ).fetchall() == [(steps[n]["observation"]["rows"][0][-1],)]
        for write, read in ((19, 20), (21, 23)):
            db.execute(commands[write])
            assert db.execute(commands[read]).fetchall() == [
                tuple(map(int, r)) for r in steps[read - 1]["observation"]
            ]
        listing: str = "SELECT table_name FROM duckdb_tables() WHERE table_name IN ('BACKUP','QUANTITIES','TOTALS')"
        db.execute(commands[24])
        assert db.execute(listing).fetchall() == [(r[0],) for r in steps[24]["observation"]["rows"]]
        db.execute(commands[26])
        assert db.execute(
            "SELECT column_name, comment FROM duckdb_columns() WHERE table_name='QUANTITIES' ORDER BY column_index"
        ).fetchall() == [(r[0], r[2]) for r in steps[26]["observation"]["rows"]]
        db.execute(commands[30])
        assert db.execute(listing).fetchall() == steps[30]["observation"]["rows"]
    prefix: str = source.split("; SELECT")[0]
    clone: str = (
        prefix
        + "; CREATE TRANSIENT DYNAMIC TABLE C CLONE TOTALS TARGET_LAG = DOWNSTREAM WAREHOUSE = ANALYTICS"
    )
    conversion = sqlbabel.convert(
        sql=clone
        + "; INSERT INTO BASE_UNITS VALUES (4, 30); ALTER DYNAMIC TABLE TOTALS REFRESH; SELECT ID, UNITS FROM C ORDER BY ID",
        options=options,
    )
    assert conversion.converted
    with duckdb.connect() as db:
        assert db.execute(conversion.sql).fetchall() == [(1, 5), (2, 11)]
        assert db.execute("SELECT * FROM TOTALS ORDER BY ID").fetchall() == [
            (1, 5),
            (2, 11),
            (4, 32),
        ]
    for sql in (
        prefix.replace("DOWNSTREAM", "'5 minutes'"),
        prefix.replace("FULL", "INCREMENTAL"),
        prefix.replace("ON_CREATE", "ON_SCHEDULE"),
        prefix.replace("FROM BASE_UNITS", "FROM OTHER"),
        prefix + "; ALTER DYNAMIC TABLE TOTALS SUSPEND",
        prefix + "; ALTER DYNAMIC TABLE TOTALS SET TARGET_LAG = DOWNSTREAM",
        prefix + "; DROP DYNAMIC TABLE TOTALS; ALTER DYNAMIC TABLE TOTALS REFRESH",
        clone + "; ALTER DYNAMIC TABLE C REFRESH",
        clone + "; ALTER DYNAMIC TABLE TOTALS RENAME TO C",
        clone + "; DROP DYNAMIC TABLE BASE_UNITS",
    ):
        conversion = sqlbabel.convert(sql=sql, options=options)
        assert not conversion.converted and not conversion.sql, sql


@pytest.mark.parametrize(
    "test_case",
    (
        ReadTestCase("insert", 3, "INSERT INTO ORDERS VALUES (3, 8)"),
        ReadTestCase("empty", 0, "DELETE FROM ORDERS"),
    ),
    ids=lambda case: case.description,
)
def test_given_transient_table_when_showing_kind_then_reports_actual_table_and_rows(
    test_case: ReadTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / RELATION_RECEIPT).read_text())["steps"]
    setup: str = "; ".join(step["sql"] for step in steps[:3]).replace("PRODUCTS.INVENTORY.", "")
    source: str = (
        setup
        + """; SHOW TABLES ->> SELECT "name", "kind", "rows" FROM $1 WHERE "name" = 'ORDERS' """
    )
    result: sqlbabel.Conversion = sqlbabel.convert(
        sql=source, options=sqlbabel.ConvertOptions(no_config=True)
    )
    assert steps[9]["observation"]["rows"] == [["ORDERS", "TRANSIENT", "2"]]
    assert (
        result.converted and result.report["known_differences"][0]["name"] == "catalogue_attributes"
    )
    with duckdb.connect() as db:
        assert db.execute(result.sql).fetchall() == [("ORDERS", "TABLE", 2)]
        db.execute(test_case.query)
        assert db.execute(duckdb.extract_statements(result.sql)[-1]).fetchall() == [
            ("ORDERS", "TABLE", test_case.expected_step)
        ]
    strict: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(no_config=True, strict=True)
    assert not sqlbabel.convert(sql=source, options=strict).converted


@pytest.mark.parametrize(
    "test_case",
    (ReadTestCase("three", 16, "3"), ReadTestCase("seven", 20, "7")),
    ids=lambda case: case.description,
)
def test_given_sequence_when_advanced_then_show_reads_next_without_consuming_it(
    test_case: ReadTestCase,
) -> None:
    source: str = f"""CREATE SEQUENCE IDS START = 13 INCREMENT = {test_case.query} ORDER;
        SHOW SEQUENCES IN SCHEMA ->> SELECT "name", "next_value", "interval", "ordered" FROM $1 WHERE "name" = 'IDS'"""
    result: sqlbabel.Conversion = sqlbabel.convert(
        sql=source, options=sqlbabel.ConvertOptions(no_config=True)
    )
    assert result.converted
    with duckdb.connect() as db:
        assert db.execute(result.sql).fetchall() == [("IDS", 13, int(test_case.query), "Y")]
        assert db.execute("SELECT nextval('IDS')").fetchall() == [(13,)]
        assert db.execute(duckdb.extract_statements(result.sql)[-1]).fetchall() == [
            ("IDS", test_case.expected_step, int(test_case.query), "Y")
        ]
        assert db.execute("SELECT nextval('IDS')").fetchall() == [(test_case.expected_step,)]


@pytest.mark.parametrize(
    "test_case",
    (
        ReadTestCase("drop", 0, "DROP MACRO CALC_SCALE"),
        ReadTestCase("unrelated", 1, "CREATE MACRO OTHER(N) AS N"),
    ),
    ids=lambda case: case.description,
)
def test_given_javascript_when_showing_the_macro_then_reports_sql_or_refuses(
    test_case: ReadTestCase,
) -> None:
    source: str = """CREATE FUNCTION CALC_SCALE(N DOUBLE) RETURNS DOUBLE LANGUAGE JAVASCRIPT AS 'return N * 3;';
        SHOW USER FUNCTIONS IN SCHEMA ->> SELECT "name", "description", "language" FROM $1 WHERE "name" = 'CALC_SCALE'"""
    result: sqlbabel.Conversion = sqlbabel.convert(
        sql=source, options=sqlbabel.ConvertOptions(no_config=True)
    )
    assert (
        result.converted and result.report["known_differences"][0]["name"] == "catalogue_attributes"
    )
    with duckdb.connect() as db:
        assert db.execute(result.sql).fetchall() == [("CALC_SCALE", "user-defined function", "SQL")]
        db.execute(test_case.query)
        assert (
            len(db.execute(duckdb.extract_statements(result.sql)[-1]).fetchall())
            == test_case.expected_step
        )
    for options in (
        sqlbabel.ConvertOptions(no_config=True, strict=True),
        sqlbabel.ConvertOptions(no_config=True, allow={"catalogue_attributes": False}),
    ):
        result = sqlbabel.convert(sql=source, options=options)
        assert not result.converted and "catalogue_attributes" in str(result.report["refusals"])

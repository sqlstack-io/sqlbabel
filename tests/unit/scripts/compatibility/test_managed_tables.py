"""Check local snapshots against the downstream-only leaf recording."""

import json
import os
from pathlib import Path

import duckdb
import pytest

import sqlbabel
from scripts.compatibility._helpers.inputs import script_assessments
from scripts.compatibility.constants import (
    LIFECYCLE_RECEIPT,
    MANAGED_RECEIPT,
    RELATION_RECEIPT,
    RESTORE_RECEIPT,
)
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import (
    CommandTestCase,
    ScriptTestCase,
    SessionTestCase,
)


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

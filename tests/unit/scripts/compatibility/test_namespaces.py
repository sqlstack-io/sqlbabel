"""A single command cannot inherit the state of a recorded namespace session."""

import json
import os
from pathlib import Path

import duckdb
import pytest

import sqlbabel
from scripts.compatibility._helpers.inputs import namespace_assessments
from scripts.compatibility.constants import NAMESPACE_RECEIPT
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import (
    ColumnTestCase,
    CommandTestCase,
    NamespaceTestCase,
    ReviewTestCase,
    SessionTestCase,
)


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 2), SessionTestCase("strict", True, 2)),
    ids=lambda case: case.description,
)
def test_given_table_backups_when_the_source_refreshes_then_the_copy_keeps_its_rows(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    receipt: Path = root / "convert/snowflake/managed_tables/receipts/table_restores.json"
    steps: list[Row] = json.loads(receipt.read_text())["steps"]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    for before, listing, after, expected in (
        (steps[:7], steps[7], [8, 9, 11, 12], (11, 12)),
        ([*steps[:5], steps[8], *steps[13:16]], steps[16], [17, 18, 19, 20, 22], (19, 22)),
    ):
        setup: str = "; ".join(step["sql"].replace(" COMMENT = 'Example'", "") for step in before)
        binding: str = f"/* sqlbabel:backup_id={listing['rows'][0][0]} */"
        sql: str = f"{setup} {binding}; " + "; ".join(steps[n]["sql"] for n in after)
        result: sqlbabel.Conversion = sqlbabel.convert(sql=sql, options=options)
        assert result.converted
        by_type: dict[duckdb.StatementType, list[list[list[str]]]] = {}
        with duckdb.connect() as db:
            for statement in duckdb.extract_statements(result.sql):
                db.execute(statement)
                by_type.setdefault(statement.type, []).append(
                    [[str(value)] for (value,) in db.fetchall()]
                )
        reads: list[list[list[str]]] = by_type[duckdb.StatementType.SELECT]
        assert len(reads) == test_case.expected_rows
        assert reads == [steps[n]["rows"] for n in expected]
        for changed in (
            sql.replace(binding, ""),
            sql.replace("backup_id=0", "backup_id=f"),
            sql.replace("FROM BACKUP SET ARCHIVE", "FROM BACKUP SET OTHER"),
            sql.replace("TABLE PRODUCTS.SAMPLES.", "TABLE PRODUCTS.OTHER.", 1),
            sql.replace("FROM ARCHIVE.PUBLIC.COPY_", "FROM PRODUCTS.PUBLIC.COPY_"),
        ):
            assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 2), SessionTestCase("strict", True, 2)),
    ids=lambda case: case.description,
)
def test_given_a_bound_backup_when_the_source_changes_then_the_restore_stays_frozen(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    receipt: Path = root / "convert/snowflake/managed_tables/receipts/populated_restores.json"
    steps: list[Row] = json.loads(receipt.read_text())["steps"]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    for start, seed in ((5, steps[:5]), (13, [*steps[:5], steps[10]])):
        create, add, listing, restore, _, later, source, copy = steps[start : start + 8]
        setup: str = "; ".join(item["sql"].split(" COMMENT =")[0] for item in [*seed, create, add])
        binding: str = f"/* sqlbabel:backup_id={listing['rows'][0][0]} */"
        for first, second in ((restore, later), (later, restore)):
            sql: str = f"{setup} {binding}; {first['sql']}; {second['sql']}; {source['sql']}; {copy['sql']}"
            result: sqlbabel.Conversion = sqlbabel.convert(sql=sql, options=options)
            assert result.converted
            by_type: dict[duckdb.StatementType, list[list[list[str]]]] = {}
            with duckdb.connect() as db:
                for statement in duckdb.extract_statements(result.sql):
                    db.execute(statement)
                    by_type.setdefault(statement.type, []).append(
                        [[str(value)] for (value,) in db.fetchall()]
                    )
            reads: list[list[list[str]]] = by_type[duckdb.StatementType.SELECT]
            assert len(reads) == test_case.expected_rows
            assert reads == [source["rows"], copy["rows"]]
            for changed in (
                sql.replace(binding, ""),
                sql.replace("backup_id=0", "backup_id=f"),
                sql.replace("FROM BACKUP SET ARCHIVE", "FROM BACKUP SET OTHER"),
            ):
                assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (SessionTestCase("default", False, 4), SessionTestCase("strict", True, 4)),
    ids=lambda case: case.description,
)
def test_given_a_local_tag_when_removed_then_the_recorded_value_disappears(
    test_case: SessionTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    steps: list[Row] = json.loads((root / NAMESPACE_RECEIPT).read_text())["steps"]
    setup: str = "CREATE TRANSIENT DATABASE products; CREATE TRANSIENT SCHEMA products.orders; "
    sql: str = setup + "; ".join(step["sql"] for step in steps[44:53])
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        no_config=True, strict=test_case.strict
    )
    read: sqlbabel.Conversion = sqlbabel.convert(sql=sql, options=options)
    assert read.converted
    by_type: dict[duckdb.StatementType, list[list[list[str | None]]]] = {}
    with duckdb.connect() as db:
        for statement in duckdb.extract_statements(read.sql):
            db.execute(statement)
            by_type.setdefault(statement.type, []).append([list(row) for row in db.fetchall()])
    results: list[list[list[str | None]]] = by_type[duckdb.StatementType.SELECT]
    assert len(results) == test_case.expected_rows
    assert results == [step["observation"] for step in steps[46:53:2]]
    for changed in (
        sql.replace("'PRODUCTS.ORDERS'", "'PRODUCTS.UNKNOWN'"),
        sql.replace("'PRODUCTS.PUBLIC.LABEL'", "'PRODUCTS.PUBLIC.OTHER'"),
        sql.replace("'SCHEMA'", "'DATABASE'"),
        sql.replace(steps[50]["sql"], steps[46]["sql"]),
    ):
        assert not sqlbabel.convert(sql=changed, options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (
        ColumnTestCase("TRUE", False),
        ColumnTestCase("false", False),
        ColumnTestCase("NULL", False),
        ColumnTestCase("CURRENT_DATE", False),
        ColumnTestCase("Current_Timestamp", False),
        ColumnTestCase("CURRENT_TIME", False),
        ColumnTestCase("CURRENT_USER", False),
        ColumnTestCase("CURRENT_ROLE", False),
        ColumnTestCase("LOCALTIME", False),
        ColumnTestCase("LOCALTIMESTAMP", False),
        ColumnTestCase("SYSDATE", False),
        ColumnTestCase("USER", False),
        ColumnTestCase("SELECT", False),
        ColumnTestCase("QUALIFY", False),
        ColumnTestCase("ID", True),
        ColumnTestCase("order_id", True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_namespace_column_when_used_as_an_expression_then_only_names_convert(
    test_case: ColumnTestCase,
) -> None:
    column: str = test_case.description
    conversion: sqlbabel.Conversion = sqlbabel.convert(
        sql=(
            f"CREATE TRANSIENT DATABASE d; CREATE TABLE d.public.t ({column} INT); "
            f"INSERT INTO d.public.t VALUES (7); SELECT {column} FROM d.public.t ORDER BY {column};"
        ),
        options=sqlbabel.ConvertOptions(no_config=True, strict=True),
    )
    assert conversion.converted == test_case.expected_converted
    assert bool(conversion.sql) == test_case.expected_converted


@pytest.mark.parametrize(
    "test_case",
    (CommandTestCase("default", False, "SBL0002"), CommandTestCase("strict", True, "SBL0002")),
    ids=lambda case: case.description,
)
def test_given_namespace_commands_when_converting_alone_then_refusals_match(
    test_case: CommandTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    baseline: Row = json.loads(Path("coverage/translation/results-baseline.json").read_text())
    items: dict[str, Row] = namespace_assessments(snapshot=root, forms=baseline["forms"])
    packet: Row = json.loads((root / NAMESPACE_RECEIPT).read_text())
    assert len(items) == 41
    assert sum(item["outcome"] == "partial" for item in items.values()) == 15
    assert len(packet["offline"]) == 15
    reasons: dict[str, str] = {}
    for form in packet["offline"]:
        assert items[form]["case_id"] and items[form]["reason"]
        assert items[form]["refusals"] == [test_case.expected_code]
    for form, item in items.items():
        conversion: sqlbabel.Conversion = sqlbabel.convert(
            sql=item["sql"],
            options=sqlbabel.ConvertOptions(strict=test_case.strict, no_config=True),
        )
        assert not conversion.converted and not conversion.sql, form
        assert [d.code for d in conversion.diagnostics] == item["refusals"], form
        reasons[form] = conversion.report["refusals"][0]["reason"]
    for form in packet["offline"]:
        assert " needs " in reasons[form], form
    assert "access rights" in reasons["sf.ddl.create-database.create-database-from-listing"]
    assert "remote primary" in reasons["sf.ddl.create-database.create-database-as-replica"]
    assert "deployment plan" in reasons["sf.ddl.create-schema.define-schema"]


@pytest.mark.parametrize(
    "test_case",
    (
        NamespaceTestCase("default", False, "ARCHIVE_DB"),
        NamespaceTestCase("strict", True, "ARCHIVE_DB"),
    ),
    ids=lambda case: case.description,
)
def test_given_local_namespaces_when_cloned_and_swapped_then_recorded_rows_match(
    test_case: NamespaceTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    packet: Row = json.loads((root / NAMESPACE_RECEIPT).read_text())
    steps: dict[int, Row] = {s["step"]: s for s in packet["steps"]}
    # Project out service settings, comments and metadata reads. Compare only table contents
    # and the presence of user-created objects, never Snowflake's system schemas.
    script: tuple[int, ...] = (
        1,
        4,
        7,
        8,
        9,
        10,
        11,
        12,
        13,
        14,
        16,
        17,
        18,
        35,
        36,
        37,
        38,
        39,
        40,
        42,
        43,
        44,
        54,
        56,
    )
    sql: str = ";\n".join(steps[i]["sql"].partition(" COMMENT =")[0] for i in script)
    conversion: sqlbabel.Conversion = sqlbabel.convert(
        sql=sql, options=sqlbabel.ConvertOptions(no_config=True, strict=test_case.strict)
    )
    assert conversion.converted and conversion.sql
    statements: list[duckdb.Statement] = duckdb.extract_statements(conversion.sql)
    by_type: dict[duckdb.StatementType, list[list[list[str]]]] = {}
    with duckdb.connect() as db:
        for statement in statements[:-1]:
            db.execute(statement)
            results: list[list[str]] = [[str(row[0])] for row in db.fetchall()]
            by_type.setdefault(statement.type, []).append(results)
        assert by_type[duckdb.StatementType.SELECT] == [
            steps[i]["observation"] for i in (9, 12, 13, 17, 18, 36, 38, 39, 43, 44)
        ]
        schemas: list[tuple[str]] = db.execute(
            "SELECT schema_name FROM duckdb_schemas() WHERE database_name='PRODUCTS' "
            "AND schema_name <> 'main' ORDER BY 1"
        ).fetchall()
        assert [s[0] for s in schemas] == [s[0] for s in steps[55]["observation"]["rows"][1:]]
        db.execute(statements[-1])
        assert db.execute(
            "SELECT database_name FROM duckdb_databases() WHERE NOT internal"
            " AND database_name <> 'memory'"
        ).fetchall() == [(test_case.expected_database,)]


@pytest.mark.parametrize(
    "test_case",
    (CommandTestCase("default", False, "SBL0002"), CommandTestCase("strict", True, "SBL0002")),
    ids=lambda case: case.description,
)
def test_given_untracked_or_unsupported_namespace_effects_when_converting_then_refuse_all(
    test_case: CommandTestCase,
) -> None:
    for tail in (
        "DROP DATABASE OTHER",
        "CREATE TRANSIENT DATABASE ARCHIVE CLONE OTHER",
        "CREATE TRANSIENT SCHEMA PRODUCTS.ORDERS COMMENT = 'important'",
        "ALTER SCHEMA PRODUCTS.PUBLIC ENABLE MANAGED ACCESS",
        "ALTER DATABASE PRODUCTS SWAP WITH OTHER",
        "ALTER DATABASE PRODUCTS RENAME TO PRODUCTS",
        "ALTER DATABASE PRODUCTS RENAME TO ARCHIVE; DROP DATABASE PRODUCTS",
        "CREATE TRANSIENT SCHEMA PRODUCTS.PUBLIC",
        "CREATE TRANSIENT SCHEMA PRODUCTS.SQLBABEL_SWAP",
        "CREATE TABLE PRODUCTS.PUBLIC.ITEMS (ID INT NOT NULL)",
        "DROP DATABASE PRODUCTS; CREATE TRANSIENT SCHEMA PRODUCTS.ORDERS",
    ):
        conversion: sqlbabel.Conversion = sqlbabel.convert(
            sql=f"CREATE TRANSIENT DATABASE PRODUCTS; {tail}",
            options=sqlbabel.ConvertOptions(no_config=True, strict=test_case.strict),
        )
        assert not conversion.converted and not conversion.sql, tail
        assert test_case.expected_code in [d.code for d in conversion.diagnostics], tail
    foreign: sqlbabel.Conversion = sqlbabel.convert(
        sql="CREATE TRANSIENT DATABASE PRODUCTS; DROP SCHEMA OTHER.PUBLIC",
        options=sqlbabel.ConvertOptions(no_config=True, strict=test_case.strict),
    )
    assert not foreign.converted and not foreign.sql
    assert [d.code for d in foreign.diagnostics] == ["SBL0001"]


@pytest.mark.parametrize(
    "test_case",
    (
        ReviewTestCase(
            "strict result", "sf.ddl.alter-database.primary", "matching", "strict outcome changed"
        ),
        ReviewTestCase(
            "strict refusal", "sf.ddl.alter-database.primary", "refused", "strict outcome changed"
        ),
        ReviewTestCase(
            "signed refusal now matches",
            "sf.ddl.alter-database.set",
            "matching",
            "strict outcome changed",
        ),
        ReviewTestCase(
            "unsigned refusal",
            "sf.ddl.alter-database.rename-to",
            "refused",
            "strict outcome changed",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_namespace_evidence_when_inputs_change_then_stale_counts_are_rejected(
    test_case: ReviewTestCase, tmp_path: Path
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    baseline: Row = json.loads(Path("coverage/translation/results-baseline.json").read_text())
    baseline["forms"][test_case.original] = test_case.replacement
    with pytest.raises(InputMismatch, match=test_case.expected_message):
        namespace_assessments(snapshot=root, forms=baseline["forms"])
    path: Path = tmp_path / NAMESPACE_RECEIPT
    path.parent.mkdir(parents=True)
    path.write_text("{}")
    with pytest.raises(InputMismatch, match="reviewed receipt"):
        namespace_assessments(snapshot=tmp_path, forms=baseline["forms"])


@pytest.mark.parametrize(
    "test_case",
    (
        ReviewTestCase(
            "another form signed",
            "corrected-form:sf.ddl.alter-database.set",
            "corrected-form:sf.ddl.alter-database.rename-to",
            "unsigned or stale correction",
        ),
        ReviewTestCase(
            "reason changed after review",
            "The old answer repeated source database attributes",
            "Different reason",
            "unsigned or stale correction",
        ),
        ReviewTestCase(
            "unknown scope", 'scope = "full"', 'scope = "other"', "unsigned or stale correction"
        ),
        ReviewTestCase(
            "missing timestamp", "reviewed_utc =", "other =", "unsigned or stale correction"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_correction_when_its_review_does_not_match_then_reject_the_refusal(
    test_case: ReviewTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"]).resolve()
    source: Path = Path("coverage/translation")
    baseline: Row = json.loads((source / "results-baseline.json").read_text())
    target: Path = tmp_path / source
    (target / "reviews").mkdir(parents=True)
    (target / "obligations").symlink_to((source / "obligations").resolve())
    for name in ("corrected-forms.toml", "reviews/results.toml"):
        text: str = (source / name).read_text()
        (target / name).write_text(text.replace(test_case.original, test_case.replacement))
    monkeypatch.chdir(tmp_path)
    with pytest.raises(InputMismatch, match=test_case.expected_message):
        namespace_assessments(snapshot=root, forms=baseline["forms"])

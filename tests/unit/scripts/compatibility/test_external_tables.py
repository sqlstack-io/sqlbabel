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
from scripts.compatibility.constants import EXTERNAL_RECEIPT
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import (
    CommandTestCase,
    ReadTestCase,
    StaleTestCase,
)


@pytest.mark.parametrize(
    "test_case",
    (
        ReadTestCase("add files", 16, 12),
        ReadTestCase("refresh", 20, 12),
        ReadTestCase("manual partition", 31, 27),
        ReadTestCase("inferred schema", 36, 35),
    ),
    ids=lambda case: case.description,
)
def test_given_external_tables_when_reading_parquet_then_registered_rows_match(
    test_case: ReadTestCase, tmp_path: Path
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    external_receipt: Row = json.loads((root / EXTERNAL_RECEIPT).read_text())
    path: Path = tmp_path / "REGION=west" / "customer's orders.parquet"
    path.parent.mkdir()
    pq.write_table(pa.table(external_receipt["fixture"]["columns"]), path)
    observations: dict[int, list[list[str | None]]] = {
        s["step"]: s.get("observation", []) for s in external_receipt["steps"]
    }
    statements: dict[int, str] = {s["step"]: s["sql"] for s in external_receipt["steps"]}
    conversion: sqlbabel.Conversion = sqlbabel.convert(
        sql=statements[test_case.create_step],
        options=sqlbabel.ConvertOptions(
            no_config=True, bindings={"@TEST_DATA.PUBLIC.LAKE": str(path)}
        ),
    )
    assert conversion.converted and conversion.report["warnings"]
    with duckdb.connect() as db:
        db.execute("ATTACH ':memory:' AS TEST_DATA")
        db.execute("CREATE SCHEMA TEST_DATA.PUBLIC")
        db.execute(conversion.sql)
        rows: list[tuple[str | None, ...]] = db.execute(
            f"SELECT COLUMNS(*)::VARCHAR FROM ({statements[test_case.expected_step]})"
        ).fetchall()
        assert len(rows) == 3
        assert list(map(list, rows)) == observations[test_case.expected_step]
    assert observations[14] == observations[18] == observations[29] == observations[33] == []
    assert observations[5] == [["LAKE", "External Named"]]
    assert observations[7] == [["COPY_STAGE", "External Named"], ["LAKE", "External Named"]]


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

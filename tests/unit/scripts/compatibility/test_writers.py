"""Exact programs, not spelling or raw receipt matches, identify writer evidence."""

import base64
import json
from pathlib import Path

import duckdb
import pytest

from scripts.compatibility._helpers.compose import _bound_read, _gap
from scripts.compatibility._helpers.receipts import (
    digest,
    direct_key,
    source_context,
    validate_receipt,
)
from scripts.compatibility._helpers.route_forms import pin_losses
from scripts.compatibility._helpers.route_rows import effect_key
from scripts.compatibility._helpers.writers import (
    contract_key,
    metric_probe,
    metric_read,
    reader_follows_input,
    require_metric_variation,
    writer_link,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import (
    OpenInputTestCase,
    ScriptedTestCase,
    WriterTestCase,
)


@pytest.mark.parametrize(
    "test_case",
    (
        ScriptedTestCase("copied day", {"expression": "31"}, False),
        ScriptedTestCase("dummy read", {"expression": "31 + length(t) * 0"}, False),
        ScriptedTestCase("local day", {"expression": "day(CAST(left(t, 19) AS TIMESTAMP))"}, True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_zoned_timestamp_when_only_the_input_changes_then_require_the_read_to_follow(
    test_case: ScriptedTestCase,
) -> None:
    cell: str = "'2024-12-31 23:30:00.250 -0800'"
    expression: object = test_case.conversion["expression"]
    row: Row = {
        "inputs": [{"type": "TIMESTAMP_TZ", "cells": [cell]}],
        "mode": "default",
        "source_sql": f"WITH input AS (SELECT CAST({cell} AS TIMESTAMP_TZ) AS t) SELECT DAYOFMONTH(t) AS r FROM input",
        "conversion": {
            "sql": f"WITH input AS (SELECT {cell} AS t) SELECT {expression} AS r FROM input"
        },
    }
    with duckdb.connect() as db:
        assert reader_follows_input(connection=db, row=row) == test_case.expected_scripted


@pytest.mark.parametrize(
    "test_case",
    (
        ScriptedTestCase("copied equality", {"expression": "TRUE"}, False),
        ScriptedTestCase("live comparison", {"expression": "MIN(t) = MAX(t)"}, True),
    ),
    ids=lambda case: case.description,
)
def test_given_equal_timestamps_when_one_changes_then_the_comparison_must_change(
    test_case: ScriptedTestCase,
) -> None:
    cell: str = "'2024-01-15 10:00:00 +00:00'"
    cast: str = f"CAST({cell} AS TIMESTAMP_TZ(9))"
    inputs: str = f"WITH input AS (SELECT {cast} AS t UNION ALL SELECT {cast})"
    reader: str = inputs.replace("TIMESTAMP_TZ(9)", "TIMESTAMPTZ")
    row: Row = {
        "inputs": [{"type": "TIMESTAMP_TZ(9)", "cells": [cell, cell]}],
        "mode": "default",
        "source_sql": f"{inputs} SELECT MIN(t) = MAX(t) FROM input",
        "conversion": {"sql": f"{reader} SELECT {test_case.conversion['expression']} FROM input"},
    }
    with duckdb.connect() as db:
        assert reader_follows_input(connection=db, row=row) == test_case.expected_scripted


@pytest.mark.parametrize(
    "test_case",
    (
        WriterTestCase(
            "Databricks setup", "databricks", "bigquery", expected_error="context_review"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_bound_receipts_when_repinned_then_only_identical_cases_keep_credit(
    test_case: WriterTestCase,
    tmp_path: Path,
) -> None:
    row: Row = {
        "source": "snowflake",
        "ref": "q",
        "hash": "source",
        "source_setup": ["CREATE TABLE t(x INT)"],
        "source_sql": "SELECT x FROM t",
        "profile": "default",
        "policy_sha256": "policy",
        "parameters": {},
        "pinned": {},
        "order": "Bag",
        "bindings": [],
        "clock": None,
        "inputs": [],
        "overrides": {},
        "effect": None,
        "expected": {"outcome": "rows"},
        "baseline_statement": {"outcome": "matching"},
        "pin": {"commit": "before"},
    }
    receipt: Row = {
        "hash": "source",
        "supplement": {
            "source": "source",
            "target": test_case.target,
            "source_context": source_context(row),
        },
    }
    row["pin"] = {"commit": "after"}
    assert _bound_read(row=row, supplemental=receipt)
    other: Row = {"supplement": {**receipt["supplement"], "target": test_case.other}}
    assert not _bound_read(row=row, supplemental=other)
    assert not _bound_read(row={**row, "source_setup": []}, supplemental=receipt)
    assert not _bound_read(row={**row, "expected": {"outcome": "error"}}, supplemental=receipt)
    link: Row = {"state": "direct_only", "program": {"setup": []}}
    for setup in ([], row["source_setup"]):
        read: Row = {**row, "source_setup": setup, "conversion": {"setup": setup}}
        receipt["supplement"]["source_context"] = source_context(read)
        assert _gap(row=read, link=link, previous={}, supplemental=receipt) is None
        read["expected"] = {**read["expected"], "recorded_at": "changed"}
        assert (
            _gap(row=read, link=link, previous={}, supplemental=receipt) == test_case.expected_error
        )
    row.update(
        effect={"table": "t"},
        conversion={"sql": "DELETE FROM t"},
        source_sql="DELETE FROM t",
        expected={"outcome": "effect"},
    )
    program: Row = {
        "profile": "default",
        "setup": [],
        "statements": ["DELETE FROM t"],
        "probes": ["SELECT x FROM t"],
    }
    state: Path = tmp_path / "source.effect.json"
    state.write_text("{}")
    key: str = effect_key(row=row, program=program, results=tmp_path)
    row["pin"] = {"commit": "next"}
    assert effect_key(row=row, program=program, results=tmp_path) == key
    assert effect_key(row=row, program={**program, "probes": []}, results=tmp_path) != key
    state.write_text('{"rows": []}')
    assert effect_key(row=row, program=program, results=tmp_path) != key


@pytest.mark.parametrize(
    "test_case",
    (
        WriterTestCase(
            "BigQuery grouping sets",
            "bigquery",
            "databricks",
            expected_error="bigquery / open_input / allowed / groups",
        ),
        WriterTestCase(
            "Databricks rollup",
            "databricks",
            "clickhouse",
            expected_error="databricks / open_input / allowed / groups",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_pin_change_when_one_case_changes_then_other_losses_still_fail(
    test_case: WriterTestCase,
    tmp_path: Path,
) -> None:
    base: Path = tmp_path / "before"
    head: Path = tmp_path / "after"
    case: Row = {
        "writer": test_case.target,
        "input": "open_input",
        "mode": "allowed",
        "form": "groups",
        "case": "a",
        "credited": True,
        "case_passed": True,
        "reason": "rows",
        "unproven_steps": 0,
        "obligations": 1,
        "missing_obligations": 0,
        "reader_state": "matching",
        "nonempty": 2,
        "source_hash": "one",
    }
    base.write_text(json.dumps(case) + "\n" + json.dumps({**case, "case": "b"}))
    failed: Row = {**case, "case_passed": False, "credited": False}
    changed: str = json.dumps({**failed, "source_hash": "two"})
    gain: str = json.dumps({**case, "writer": test_case.other})
    head.write_text(changed + "\n" + json.dumps({**failed, "case": "b"}) + "\n" + gain)
    assert pin_losses(base=base, head=head) == [test_case.expected_error]
    head.write_text(changed)
    assert pin_losses(base=base, head=head) == [test_case.expected_error]
    for change in ({"reason": "empty", "nonempty": 0}, {"unproven_steps": 1}):
        head.write_text(
            changed + "\n" + json.dumps({**case, "case": "b", "credited": False, **change})
        )
        assert pin_losses(base=base, head=head) == [test_case.expected_error]
    partial: Row = {**case, "credited": False, "nonempty": 1, "missing_obligations": 1}
    head.write_text(
        json.dumps({**partial, "reason": "empty", "source_hash": "two"})
        + "\n"
        + json.dumps({**partial, "case": "b"})
    )
    assert pin_losses(base=base, head=head) == [test_case.expected_error]
    head.write_text(changed + "\n" + json.dumps({**failed, "case": "b", "case_passed": True}))
    assert not pin_losses(base=base, head=head)


@pytest.mark.parametrize(
    "test_case",
    (
        WriterTestCase("Databricks", "databricks", "bigquery"),
        WriterTestCase("BigQuery", "bigquery", "databricks"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_direct_receipt_when_modes_share_sql_then_neither_inherits_a_verdict(
    test_case: WriterTestCase,
) -> None:
    row: Row = {
        "hash": "source",
        "ref": "q",
        "mode": "default",
        "order": "Bag",
        "conversion": {"sql": "SELECT CAST(1 AS DECIMAL(3,2)) AS amount", "setup": []},
        "inputs": [],
        "bindings": [],
        "clock": None,
        "effect": None,
        "values": True,
        "family": None,
        "profile": "default",
        "parameters": {},
        "pinned": {},
        "fixture_schema": {},
        "policy_sha256": "policy",
        "expected_divergence": None,
        "expected": {"outcome": "rows", "columns": [{"scale": 2}]},
    }
    writer: Row = {"target": test_case.target, "revision": "reader-test"}
    missing: Row = writer_link(row=row, writer=writer, receipts={})
    assert missing["state"] == "unproved"
    receipts: dict[str, str] = {missing["key"]: "raw"}
    default: Row = writer_link(row=row, writer=writer, receipts=receipts)
    allowed: Row = writer_link(row={**row, "mode": "allowed"}, writer=writer, receipts=receipts)
    assert default["state"] == allowed["state"] == test_case.expected_state
    assert default["invocation"] != allowed["invocation"]
    assert default["contract"] == allowed["contract"]
    for change in (
        {"order": "Ordered"},
        {"bindings": [{"marker": "?", "value": "1"}]},
        {"conversion": {"sql": "SELECT CAST(1 AS DECIMAL(2,2)) AS amount", "setup": []}},
        {"expected": {"outcome": "rows", "columns": [{"scale": 1}]}},
    ):
        assert contract_key({**row, **change}) != default["contract"]
    script: Row = {**row["conversion"], "setup": ["CREATE TABLE orders(id INTEGER)"]}
    assert (
        writer_link(row={**row, "conversion": script}, writer=writer, receipts=receipts)["state"]
        == "requires_script"
    )
    assert direct_key(target=test_case.target, source_hash="source", program=script) != direct_key(
        target=test_case.target, source_hash="source", program=row["conversion"]
    )


@pytest.mark.parametrize(
    "test_case",
    (
        WriterTestCase("Databricks", "databricks", "bigquery"),
        WriterTestCase("BigQuery", "bigquery", "databricks"),
    ),
    ids=lambda case: case.description,
)
def test_given_corrupt_or_cross_target_receipts_when_indexing_then_reject_them(
    test_case: WriterTestCase,
) -> None:
    metadata: str = json.dumps(
        {
            "case_hash": "x",
            "source_dialect": test_case.target,
            "outcome": "rows",
            "arrow_sha256": digest(b"a"),
        }
    )
    record: Row = {
        "key": "x",
        "metadata": metadata,
        "metadata_sha256": digest(metadata.encode()),
        "arrow": base64.b64encode(b"a").decode(),
    }
    validate_receipt(record=record, target=test_case.target)
    with pytest.raises(InputMismatch) as mismatch:
        validate_receipt(record=record, target=test_case.other)
    assert test_case.expected_error in str(mismatch.value)
    with pytest.raises(InputMismatch, match="Arrow"):
        validate_receipt(record={**record, "arrow": "Yg=="}, target=test_case.target)


@pytest.mark.parametrize(
    "test_case",
    (
        OpenInputTestCase(
            "BigQuery orders by a key the fixture shows is never NULL",
            "bigquery",
            "WITH t AS (SELECT 2 AS x UNION ALL SELECT 1) SELECT x FROM t ORDER BY x",
            "ORDER BY x NULLS LAST",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_open_input_when_a_program_relies_on_the_fixture_then_its_receipt_does_not_credit_it(
    test_case: OpenInputTestCase,
) -> None:
    row: Row = {
        "hash": "source",
        "ref": "q",
        "mode": "default",
        "order": "Ordered",
        "conversion": {"sql": test_case.sql, "setup": []},
        "inputs": [],
        "bindings": [],
        "clock": None,
        "effect": None,
        "values": True,
        "family": None,
        "profile": "default",
        "parameters": {},
        "pinned": {},
        "fixture_schema": {},
        "policy_sha256": "policy",
        "expected_divergence": None,
        "expected": {"outcome": "rows", "columns": [{"scale": 0}]},
    }
    writer: Row = {"target": test_case.target, "revision": "reader-test"}
    fixture: Row = writer_link(row=row, writer=writer, receipts={})
    receipts: dict[str, str] = {fixture["key"]: "raw"}
    assert writer_link(row=row, writer=writer, receipts=receipts)["state"] == "direct_only"
    opened: Row = writer_link(row=row, writer=writer, receipts=receipts, open_input=True)
    assert opened["program"]["sql"].endswith(test_case.expected_ending)
    assert opened["state"] == "unproved"
    erased: Row = {**row, "source_setup": ["CREATE TABLE orders (id INT)"]}
    assert (
        writer_link(row=erased, writer=writer, receipts=receipts, open_input=True)["state"]
        == "requires_script"
    )
    assert metric_probe(erased) is None


@pytest.mark.parametrize(
    "test_case",
    (
        ScriptedTestCase(
            "a setup metric reads the changed input, even with an unrelated CTE copy",
            {
                "setup": ['CREATE TEMPORARY TABLE "T" AS SELECT 3 AS n UNION ALL SELECT 7'],
                "sql": 'WITH "INPUT" AS (SELECT 3 AS n UNION ALL SELECT 7) SELECT SUM(n) FROM "T"',
            },
            True,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_setup_when_probing_then_change_the_actual_metric_input(
    test_case: ScriptedTestCase,
) -> None:
    probe: Row | None = metric_probe({"conversion": test_case.conversion})
    assert (probe is not None) == test_case.expected_scripted
    assert probe is not None
    with duckdb.connect() as db:
        db.execute(probe["conversion"]["setup"][0])
        assert db.execute(probe["conversion"]["sql"]).fetchall() == [(17,)]
    assert metric_read(sql="SELECT maxOrNull(v) FROM (SELECT 1 AS v) AS `src`", target="clickhouse")
    assert (
        metric_read(
            sql="WITH `INPUT` AS (SELECT 3 AS n) SELECT 'SUM(n)' FROM `INPUT`",
            target="databricks",
        )
        is None
    )
    assert (
        metric_read(
            sql="SELECT 10 FROM (SELECT 3 AS n) AS metric_input /* SUM(n) */",
            target="bigquery",
        )
        is None
    )


@pytest.mark.parametrize(
    "test_case",
    (
        WriterTestCase("fixed despite aggregate", "databricks", "10 + 0 * COUNT(*)", "unproved"),
        WriterTestCase("reads both inputs", "databricks", "SUM(n)", "rows"),
    ),
    ids=lambda case: case.description,
)
def test_given_two_inputs_when_an_aggregate_is_constant_then_deny_open_credit(
    test_case: WriterTestCase,
) -> None:
    programs: dict[tuple[str, str], Row] = {
        ("default", str(n)): {
            "sql": f"WITH `src` AS (SELECT {n} AS n) SELECT {test_case.other} FROM `src`"
        }
        for n in (3, 7)
    }
    cases: dict[tuple[str, str], Row] = {}
    for selected, ref in programs:
        for mode in ("default", "allowed"):
            cases[mode, ref] = {"reason": "rows", "selected_mode": selected}
    with duckdb.connect() as db:
        values: dict[tuple[str, str], list[tuple]] = {
            key: db.execute(programs["default", key[1]]["sql"].replace("`", '"')).fetchall()
            for key in cases
        }
    cases = require_metric_variation(
        cases=cases, programs=programs, values=values, target=test_case.target
    )
    assert {case["reason"] for case in cases.values()} == {test_case.expected_state}


@pytest.mark.parametrize(
    "test_case",
    (
        ScriptedTestCase(
            "table listing",
            {
                "setup": ["CREATE TABLE items(id INT)", "CREATE TABLE extra(id INT)"],
                "sql": "SELECT count(*) FROM duckdb_tables() WHERE NOT internal",
            },
            False,
        ),
        ScriptedTestCase(
            "column listing",
            {
                "setup": ["CREATE TABLE items(id INT)", "ALTER TABLE items ADD COLUMN extra INT"],
                "sql": "SELECT count(*) FROM duckdb_columns() WHERE table_name = 'items'",
            },
            False,
        ),
        ScriptedTestCase(
            "stage listing",
            {
                "setup": [
                    "CREATE TABLE stage_files AS SELECT 'a' AS path",
                    "INSERT INTO stage_files VALUES ('b')",
                ],
                "sql": "SELECT count(*) FROM stage_files",
            },
            False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_listing_when_the_catalogue_changes_then_a_snapshot_cannot_prove_the_read(
    test_case: ScriptedTestCase,
) -> None:
    source: Row = test_case.conversion
    with duckdb.connect() as db:
        for count, statement in enumerate(source["setup"], 1):
            db.execute(statement)
            assert db.execute(source["sql"]).fetchall() == [(count,)]
            assert (
                metric_probe({"conversion": {**source, "setup": source["setup"][:count]}})
                is not None
            ) == test_case.expected_scripted

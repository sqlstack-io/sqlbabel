"""Warehouse runners read every row of each query, in order, as one JSON array a line."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from scripts.bigquery_receipts.models import RunNames
from scripts.bigquery_receipts.types import Row
from scripts.databricks_receipts.classes.client import Client
from scripts.databricks_receipts.constants import EXPECTED_COLLATION, VERSION_QUERY
from scripts.step_proofs._helpers.bigquery import bigquery_run
from scripts.step_proofs._helpers.databricks import databricks_run
from scripts.step_proofs._helpers.results import normalized
from scripts.step_proofs.main import run
from tests.unit.scripts.step_proofs._test_types import (
    BigQueryRunTestCase,
    DatabricksRunTestCase,
    RunStepProofTestCase,
)

NAMES: RunNames = RunNames(project="sandbox-project", dataset="sqlquack_run_x", dataset2="y")
DONE: Row = {"status": {"state": "DONE"}}
FAILED: Row = {"status": {"state": "DONE", "errorResult": {"reason": "invalidQuery"}}}


class Pages:
    """A BigQuery API that finishes each job at once and serves its rows in the pages given."""

    def __init__(self, *, pages: list[Row], job: Row) -> None:
        self.pages: list[Row] = pages
        self.job: Row = job
        self.paths: list[str] = []

    def __call__(self, *, method: str, path: str, body: Row | None) -> tuple[int, Row]:
        self.paths.append(path)
        if method == "POST":
            return 200, {}
        if "/queries/" in path:
            return 200, self.pages.pop(0)
        return 200, {"jobReference": {"jobId": path.split("/")[-1].split("?")[0]}, **self.job}


class Statements(Client):
    """A Databricks client answering the version query, then each statement with its rows, failing those it names."""

    def __init__(self, rows: list[list[str | None]], failing: tuple[str, ...] = ()) -> None:
        self.rows: list[list[str | None]] = rows
        self.failing: tuple[str, ...] = failing
        self.sql: list[str] = []

    def require(self, *, sql: str, schema: str | None) -> Row:
        return self.execute(sql=sql, schema=schema)

    def execute(self, *, sql: str, schema: str | None) -> Row:
        self.sql.append(sql)
        if sql == VERSION_QUERY:
            version: str = json.dumps({"dbsql_version": "2026.49"})
            return {
                "status": {"state": "SUCCEEDED"},
                "result": {"data_array": [[version, EXPECTED_COLLATION]]},
            }
        if sql in self.failing:
            return {
                "status": {
                    "state": "FAILED",
                    "error": {"message": "[USER_RAISED_EXCEPTION] g#?: x"},
                }
            }
        return {"status": {"state": "SUCCEEDED"}, "result": {"data_array": self.rows}}


@pytest.mark.parametrize(
    "test_case",
    (
        BigQueryRunTestCase(
            "rows over two pages, a NULL cell among them, the page token quoted",
            (
                {"rows": [{"f": [{"v": "3"}]}, {"f": [{"v": None}]}], "pageToken": "p/2"},
                {"rows": [{"f": [{"v": "0"}]}]},
            ),
            DONE,
            '["3"]\n[null]\n["0"]\n',
            "&pageToken=p%2F2",
        ),
        BigQueryRunTestCase(
            "a job the engine failed gives its error line",
            (),
            FAILED,
            '{"error":"invalidQuery: "}\n',
            "/jobs/",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_bigquery_jobs_when_running_then_every_row_or_the_engine_error_is_read(
    test_case: BigQueryRunTestCase,
) -> None:
    transport: Pages = Pages(pages=list(test_case.pages), job=test_case.job)
    _, results = bigquery_run(queries=["SELECT 1"], transport=transport, names=NAMES)
    assert (normalized(results[0]), test_case.expected_last_path_end in transport.paths[-1]) == (
        test_case.expected_text,
        True,
    ), test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        DatabricksRunTestCase(
            "the warehouse's release names the engine; each query keeps its rows and NULLs",
            (("2",), (None,)),
            ("SELECT a", "SELECT b"),
            "Databricks SQL 2026.49",
            ('["2"]\n[null]\n', '["2"]\n[null]\n'),
        ),
        DatabricksRunTestCase(
            "a statement the warehouse fails gives its error line",
            (("2",),),
            ("SELECT a", "SELECT raised"),
            "Databricks SQL 2026.49",
            ('["2"]\n', '{"error":"[USER_RAISED_EXCEPTION] g#?: x"}\n'),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_databricks_warehouse_when_running_then_each_query_s_rows_are_read(
    test_case: DatabricksRunTestCase,
) -> None:
    client: Statements = Statements([list(row) for row in test_case.rows], ("SELECT raised",))
    engine, results = databricks_run(queries=list(test_case.queries), client=client)
    assert (engine, tuple(normalized(text) for text in results), client.sql[0]) == (
        test_case.expected_engine,
        test_case.expected_texts,
        VERSION_QUERY,
    ), test_case.description


QUERIES: tuple[str, ...] = (
    "mutation-1.run.sql",
    "writer.guard-0.run.sql",
    "mutation-0.guard-0.run.sql",
    "writer.run.sql",
    "mutation-0.run.sql",
    "mutation-10.run.sql",
)
ERROR_LINE: str = '{"error": "g#?: x"}\n'


@pytest.mark.parametrize(
    "test_case",
    (
        RunStepProofTestCase(
            "queries run writer first, mutations in number order, each before its guard rows, "
            "and a guard row or a mutation the engine fails keeps its error",
            ("[1]\n", ERROR_LINE, "[2]\n", ERROR_LINE, ERROR_LINE, "[4]\n"),
            {
                "writer.jsonl": "[1]\n",
                "writer.guard-0.jsonl": '{"error":"g#?: x"}\n',
                "mutation-0.jsonl": "[2]\n",
                "mutation-0.guard-0.jsonl": '{"error":"g#?: x"}\n',
                "mutation-1.jsonl": '{"error":"g#?: x"}\n',
                "mutation-10.jsonl": "[4]\n",
            },
            "",
        ),
        RunStepProofTestCase(
            "a writer query the engine fails stops the run",
            (ERROR_LINE, ERROR_LINE, "[2]\n", ERROR_LINE, "[3]\n", "[4]\n"),
            {},
            "writer.run.sql failed on Engine 1: g#?: x",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_proof_queries_when_running_then_each_result_is_written_beside_its_query(
    test_case: RunStepProofTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    for name in QUERIES:
        (tmp_path / name).write_text(name, encoding="utf-8")
    seen: list[str] = []

    def results(*, writer: str, queries: list[str]) -> tuple[str, list[str]]:
        seen.extend(queries)
        return "Engine 1", list(test_case.results)

    monkeypatch.setattr(run, "_results", results)
    try:
        run.run_step_proof(["--writer", "clickhouse", "--dir", str(tmp_path)])
    except SystemExit as stop:
        stopped: str = str(stop)
    else:
        stopped = ""
    written: dict[str, str] = {
        path.name: path.read_text(encoding="utf-8") for path in sorted(tmp_path.glob("*.jsonl"))
    }
    assert (seen, written, stopped) == (
        [
            "writer.run.sql",
            "writer.guard-0.run.sql",
            "mutation-0.run.sql",
            "mutation-0.guard-0.run.sql",
            "mutation-1.run.sql",
            "mutation-10.run.sql",
        ],
        test_case.expected_files,
        test_case.expected_exit,
    ), test_case.description

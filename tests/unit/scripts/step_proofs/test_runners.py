"""Warehouse runners read every row of each query, in order, as one JSON array a line."""

from __future__ import annotations

import hashlib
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
from scripts.step_proofs.models import Ran
from tests.unit.scripts.step_proofs._test_types import (
    BigQueryRunTestCase,
    DatabricksRunTestCase,
    RunStepProofTestCase,
)

NAMES: RunNames = RunNames(project="sandbox-project", dataset="sqlquack_run_x", dataset2="y")
DONE: Row = {"status": {"state": "DONE"}, "statistics": {"query": {"cacheHit": False}}}
FAILED: Row = {"status": {"state": "DONE", "errorResult": {"reason": "invalidQuery"}}}


class Pages:
    """A BigQuery API that finishes each job at once and serves its rows in the pages given."""

    def __init__(self, *, pages: list[Row], job: Row) -> None:
        self.pages: list[Row] = pages
        self.job: Row = job
        self.paths: list[str] = []
        self.bodies: list[Row] = []

    def __call__(self, *, method: str, path: str, body: Row | None) -> tuple[int, Row]:
        self.paths.append(path)
        if body is not None:
            self.bodies.append(body)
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
        self.history: list[str] = []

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
        identifier: str = f"s{len(self.sql) - 1}"
        if sql in self.failing:
            return {
                "statement_id": identifier,
                "status": {
                    "state": "FAILED",
                    "error": {"message": "[USER_RAISED_EXCEPTION] g#?: x"},
                },
            }
        return {
            "statement_id": identifier,
            "status": {"state": "SUCCEEDED"},
            "result": {"data_array": self.rows},
        }

    def _call(self, *, method: str, path: str, body: Row | None = None, once: bool = False) -> Row:
        """Query history, listing the first statement as answered from the result cache."""
        self.history.append(path)
        return {
            "res": [
                {"query_id": "s1", "metrics": {"result_from_cache": True}},
                {"query_id": "s2", "metrics": {"result_from_cache": False}},
            ]
        }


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
    query: object = transport.bodies[0]["configuration"]["query"]  # ty: ignore[not-subscriptable]
    assert (
        normalized(results[0].text),
        test_case.expected_last_path_end in transport.paths[-1],
        bool(results[0].id),
        results[0].cached,
        query["useQueryCache"],  # ty: ignore[not-subscriptable]
    ) == (test_case.expected_text, True, True, False, False), test_case.description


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
    assert (
        engine,
        tuple(normalized(ran.text) for ran in results),
        tuple((ran.id, ran.cached) for ran in results),
        client.sql[0],
        "filter_by.statement_ids=s1&filter_by.statement_ids=s2" in client.history[0],
    ) == (
        test_case.expected_engine,
        test_case.expected_texts,
        (("s1", True), ("s2", False)),
        VERSION_QUERY,
        True,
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
RUNS: str = "".join(
    json.dumps(
        {
            "query": query,
            "id_sha256": hashlib.sha256(f"job-{k}".encode()).hexdigest(),
            "cached": k == 0,
        },
        separators=(",", ":"),
    )
    + "\n"
    for k, query in enumerate(
        (
            "writer.run.sql",
            "writer.guard-0.run.sql",
            "mutation-0.run.sql",
            "mutation-0.guard-0.run.sql",
            "mutation-1.run.sql",
            "mutation-10.run.sql",
        )
    )
)


@pytest.mark.parametrize(
    "test_case",
    (
        RunStepProofTestCase(
            "queries run writer first, mutations in number order, each before its guard rows; "
            "a guard row or a mutation the engine fails keeps its error; each run's ID is hashed",
            ("[1]\n", ERROR_LINE, "[2]\n", ERROR_LINE, ERROR_LINE, "[4]\n"),
            {
                "writer.jsonl": "[1]\n",
                "writer.guard-0.jsonl": '{"error":"g#?: x"}\n',
                "mutation-0.jsonl": "[2]\n",
                "mutation-0.guard-0.jsonl": '{"error":"g#?: x"}\n',
                "mutation-1.jsonl": '{"error":"g#?: x"}\n',
                "mutation-10.jsonl": "[4]\n",
                "runs.jsonl": RUNS,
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
        (tmp_path / name).write_bytes(f"SELECT 'QQ==\r', 'é\r\n' -- {name}".encode())
    seen: list[str] = []

    def results(*, writer: str, queries: list[str]) -> tuple[str, list[Ran]]:
        seen.extend(queries)
        return "Engine 1", [
            Ran(text=text, id=f"job-{k}", cached=k == 0) for k, text in enumerate(test_case.results)
        ]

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
            "SELECT 'QQ==\r', 'é\r\n' -- writer.run.sql",
            "SELECT 'QQ==\r', 'é\r\n' -- writer.guard-0.run.sql",
            "SELECT 'QQ==\r', 'é\r\n' -- mutation-0.run.sql",
            "SELECT 'QQ==\r', 'é\r\n' -- mutation-0.guard-0.run.sql",
            "SELECT 'QQ==\r', 'é\r\n' -- mutation-1.run.sql",
            "SELECT 'QQ==\r', 'é\r\n' -- mutation-10.run.sql",
        ],
        test_case.expected_files,
        test_case.expected_exit,
    ), test_case.description

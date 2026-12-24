"""Warehouse runners read every row of each query, in order, as one JSON array a line."""

from __future__ import annotations

import json

import pytest

from scripts.bigquery_receipts.exceptions import RefereeError
from scripts.bigquery_receipts.models import RunNames
from scripts.bigquery_receipts.types import Row
from scripts.databricks_receipts.classes.client import Client
from scripts.databricks_receipts.constants import EXPECTED_COLLATION, VERSION_QUERY
from scripts.step_proofs._helpers.bigquery import bigquery_run
from scripts.step_proofs._helpers.databricks import databricks_run
from scripts.step_proofs._helpers.results import normalized
from tests.unit.scripts.step_proofs._test_types import BigQueryRunTestCase, DatabricksRunTestCase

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
    """A Databricks client answering the version query, then each statement with its rows."""

    def __init__(self, rows: list[list[str | None]]) -> None:
        self.rows: list[list[str | None]] = rows
        self.sql: list[str] = []

    def require(self, *, sql: str, schema: str | None) -> Row:
        self.sql.append(sql)
        if sql == VERSION_QUERY:
            version: str = json.dumps({"dbsql_version": "2026.49"})
            return {"result": {"data_array": [[version, EXPECTED_COLLATION]]}}
        return {"result": {"data_array": self.rows}}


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
            "",
        ),
        BigQueryRunTestCase(
            "a job that failed stops the proof", (), FAILED, "", "", "invalidQuery"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_bigquery_jobs_when_running_then_every_row_is_read_or_the_proof_stops(
    test_case: BigQueryRunTestCase,
) -> None:
    transport: Pages = Pages(pages=list(test_case.pages), job=test_case.job)
    try:
        _, results = bigquery_run(queries=["SELECT 1"], transport=transport, names=NAMES)
    except RefereeError as error:
        outcome: tuple[str, bool, str] = ("", True, str(error))
    else:
        outcome = (
            normalized(results[0]),
            transport.paths[-1].endswith(test_case.expected_last_path_end),
            "",
        )
    assert (outcome[0], outcome[1], test_case.expected_error in outcome[2]) == (
        test_case.expected_text,
        True,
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
    ),
    ids=lambda case: case.description,
)
def test_given_a_databricks_warehouse_when_running_then_each_query_s_rows_are_read(
    test_case: DatabricksRunTestCase,
) -> None:
    client: Statements = Statements([list(row) for row in test_case.rows])
    engine, results = databricks_run(queries=list(test_case.queries), client=client)
    assert (engine, tuple(normalized(text) for text in results), client.sql[0]) == (
        test_case.expected_engine,
        test_case.expected_texts,
        VERSION_QUERY,
    ), test_case.description

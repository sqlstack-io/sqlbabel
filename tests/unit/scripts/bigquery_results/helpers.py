"""A fake BigQuery API v2 serving jobs and datasets by route, recording each call."""

from __future__ import annotations

import hashlib
import json
import re
from collections.abc import Callable
from pathlib import Path

from scripts.bigquery_receipts._helpers.values import field, row_of
from scripts.bigquery_receipts.types import Row
from scripts.bigquery_results.models import Engine

PROJECT: str = "test-project-1"
COMPILE_ERROR: Row = {"reason": "invalidQuery", "message": "Unrecognized name: nope at [2:8]"}
SCRIPT: str = "CREATE TABLE t AS SELECT 1 AS a;\nSELECT nope FROM t"
FAILING: str = "SELECT nope FROM t;"
QUERY: str = "SELECT 1 AS a"
RESULTS: Row = {
    "jobComplete": True,
    "schema": {"fields": [{"name": "a", "type": "INTEGER"}]},
    "rows": [{"f": [{"v": "1"}]}],
    "totalRows": "1",
}


def finished(*, errors: list[Row], billed: int, cached: bool = False) -> Row:
    """A finished job's reply: DONE, its errors, if any, the bytes it billed and any cache hit."""
    return {
        "status": {"state": "DONE", "errorResult": next(iter(errors), None), "errors": errors},
        "statistics": {"query": {"totalBytesBilled": str(billed), "cacheHit": cached}},
    }


class FakeBigQuery:
    """Each dry run answers `dry_errors`, each query job `job_errors` and `billed` bytes."""

    def __init__(
        self,
        *,
        dry_errors: list[Row],
        job_errors: list[Row],
        billed: int,
        cached: bool = False,
        results_status: int = 200,
        failing_drops: tuple[str, ...] = (),
    ) -> None:
        self.dry_errors: list[Row] = dry_errors
        self.job_errors: list[Row] = job_errors
        self.billed: int = billed
        self.cached: bool = cached
        self.results_status: int = results_status
        self.failing_drops: tuple[str, ...] = failing_drops
        self.created: list[str] = []
        self.dropped: list[str] = []
        self.executed: list[Row] = []

    def __call__(self, *, method: str, path: str, body: Row | None) -> tuple[int, Row]:
        sent: Row = body or {}
        bare: str = path.split("?")[0].removeprefix(f"/projects/{PROJECT}")
        route: str = re.sub(r"/(datasets|queries)/\w+", r"/\1/<n>", bare)
        dry: bool = bool(row_of(sent.get("configuration")).get("dryRun"))
        dataset: str = "".join(re.findall(r"/datasets/(\w+)", bare))
        return self._routes()[(method, route, dry)](sent, dataset)

    def _routes(self) -> dict[tuple[str, str, bool], Callable[[Row, str], tuple[int, Row]]]:
        return {
            ("POST", "/jobs", True): lambda *_: (200, finished(errors=self.dry_errors, billed=0)),
            ("POST", "/jobs", False): self._run_job,
            ("GET", "/queries/<n>", False): lambda *_: (self.results_status, RESULTS),
            ("POST", "/datasets", False): self._create,
            ("DELETE", "/datasets/<n>", False): self._drop,
            ("GET", "/datasets/<n>", False): self._dataset,
        }

    def _run_job(self, sent: Row, _: str) -> tuple[int, Row]:
        self.executed.append(sent)
        return 200, finished(errors=self.job_errors, billed=self.billed, cached=self.cached)

    def _create(self, sent: Row, _: str) -> tuple[int, Row]:
        self.created.append(str(field(value=sent, path=("datasetReference", "datasetId"))))
        return 200, {}

    def _drop(self, _: Row, dataset: str) -> tuple[int, Row]:
        replies: dict[bool, tuple[int, Row]] = {True: (403, {}), False: (204, {})}
        failing: bool = dataset in self.failing_drops
        self.dropped += [dataset][: int(not failing)]
        return replies[failing]

    def _dataset(self, _: Row, dataset: str) -> tuple[int, Row]:
        replies: dict[bool, tuple[int, Row]] = {
            True: (200, {"creationTime": "1"}),
            False: (404, {}),
        }
        return replies[dataset in self.created and dataset not in self.dropped]

    def _queries(self) -> list[Row]:
        return [row_of(row_of(job.get("configuration")).get("query")) for job in self.executed]

    def defaults(self) -> list[str]:
        """The default dataset each executed job ran in, or an empty name for none."""
        queries: list[Row] = [
            row_of(row_of(job["configuration"])["query"]) for job in self.executed
        ]
        return [str(row_of(query.get("defaultDataset")).get("datasetId", "")) for query in queries]

    def caps(self) -> list[tuple[str, bool]]:
        """Each executed job's maximumBytesBilled and whether it allowed the query cache."""
        queries: list[Row] = [
            row_of(row_of(job["configuration"])["query"]) for job in self.executed
        ]
        return [
            (str(query["maximumBytesBilled"]), bool(query["useQueryCache"])) for query in queries
        ]

    def ids_sha256(self) -> str:
        """The SHA-256 of the executed jobs' IDs, one per line, as the journal stores it."""
        ids: list[str] = [
            str(field(value=job, path=("jobReference", "jobId"))) for job in self.executed
        ]
        return hashlib.sha256("\n".join(ids).encode()).hexdigest()


def engine_of(api: FakeBigQuery) -> Engine:
    """An engine calling `api`, which never sleeps."""
    return Engine(transport=api, project=PROJECT, sleep=lambda _: None)


def case_of(sql: str) -> Row:
    """A pending query case of `sql`."""
    return {"case_reference": "case-1", "source_sql": sql}


def pending_queries(directory: Path, cases: dict[str, str]) -> Path:
    """A pending directory holding a BigQuery query case per reference and SQL in `cases`."""
    directory.mkdir()
    for number, (reference, sql) in enumerate(cases.items()):
        case: Row = {"source_dialect": "bigquery", "case_reference": reference, "source_sql": sql}
        (directory / f"{number}.json").write_text(json.dumps(case))
    return directory


def answered_line(reference: str, sql: str, fields: Row) -> Row:
    """A journal row answering query case `reference` with `sql`, with `fields` added."""
    return {"key": reference, "sql_sha256": hashlib.sha256(sql.encode()).hexdigest(), **fields}

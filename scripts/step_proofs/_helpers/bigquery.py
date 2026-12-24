"""Running a step proof's queries as sandbox BigQuery jobs, capped in bytes and time."""

from __future__ import annotations

import json
import urllib.parse

from scripts.bigquery_receipts._helpers.jobs import call, execute, said
from scripts.bigquery_receipts._helpers.values import row_of, rows_of
from scripts.bigquery_receipts.constants import ENGINE_IDENTITY, LOCATION
from scripts.bigquery_receipts.models import JobResult, RunNames
from scripts.bigquery_receipts.types import Row, Transport
from scripts.step_proofs._helpers.results import failed
from scripts.step_proofs.models import Ran


def bigquery_run(
    *, queries: list[str], transport: Transport, names: RunNames
) -> tuple[str, list[Ran]]:
    """The engine and each query's rows or error line, one uncached job each, with its job."""
    return ENGINE_IDENTITY, [_ran(transport=transport, sql=sql, names=names) for sql in queries]


def _ran(*, transport: Transport, sql: str, names: RunNames) -> Ran:
    """A job's rows or error line, its ID, and whether its results came from BigQuery's cache."""
    job: JobResult = execute(transport=transport, sql=sql, names=names, cache=False)
    job_id: str = str(row_of(job.raw.get("jobReference")).get("jobId") or "")
    cached: bool = bool(row_of(row_of(job.raw.get("statistics")).get("query")).get("cacheHit"))
    if job.errors:
        return Ran(
            text=failed(said(errors=list(job.errors), names=names)), id=job_id, cached=cached
        )
    return Ran(
        text=_rows(transport=transport, job_id=job_id, names=names), id=job_id, cached=cached
    )


def _rows(*, transport: Transport, job_id: str, names: RunNames) -> str:
    """A finished job's rows, every page, cells as text or null."""
    lines: list[str] = []
    token: str = ""
    while True:
        page: str = f"&pageToken={urllib.parse.quote(token, safe='')}" if token else ""
        path: str = f"/projects/{names.project}/queries/{job_id}?location={LOCATION}{page}"
        _, reply = call(transport=transport, request=("GET", path, None), names=names)
        lines.extend(json.dumps(_cells(row)) + "\n" for row in rows_of(reply.get("rows")))
        token = str(reply.get("pageToken") or "")
        if not token:
            return "".join(lines)


def _cells(row: Row) -> list[object]:
    return [row_of(cell).get("v") for cell in rows_of(row.get("f"))]

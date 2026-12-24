"""Running a step proof's queries as sandbox BigQuery jobs, capped in bytes and time."""

from __future__ import annotations

import json
import urllib.parse

from scripts.bigquery_receipts._helpers.jobs import call, execute, said
from scripts.bigquery_receipts._helpers.values import row_of, rows_of
from scripts.bigquery_receipts.constants import ENGINE_IDENTITY, LOCATION
from scripts.bigquery_receipts.exceptions import RefereeError
from scripts.bigquery_receipts.models import JobResult, RunNames
from scripts.bigquery_receipts.types import Row, Transport


def bigquery_run(
    *, queries: list[str], transport: Transport, names: RunNames
) -> tuple[str, list[str]]:
    """The engine and each query's rows, one JSON array a line, each query one job in order."""
    return ENGINE_IDENTITY, [_rows(transport=transport, sql=sql, names=names) for sql in queries]


def _rows(*, transport: Transport, sql: str, names: RunNames) -> str:
    """A finished job's rows, every page, each row's cells as text or null."""
    job: JobResult = execute(transport=transport, sql=sql, names=names)
    if job.errors:
        raise RefereeError(f"{sql[:200]!r} failed: {said(errors=list(job.errors), names=names)}")
    job_id: str = str(row_of(job.raw["jobReference"])["jobId"])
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

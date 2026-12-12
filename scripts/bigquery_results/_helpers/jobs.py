"""BigQuery jobs for the result recorders: one jobs.insert per run, each with its own job ID."""

from __future__ import annotations

import hashlib
import json
import re
import uuid

from scripts.bigquery_receipts._helpers.jobs import errors_of
from scripts.bigquery_receipts._helpers.values import count_of, items_of, row_of, rows_of
from scripts.bigquery_receipts.constants import (
    ATTEMPTS,
    BACKOFF_LIMIT_SECONDS,
    BACKOFF_SECONDS,
    DONE_STATE,
    EMAIL_MARK,
    EMAIL_PATTERN,
    HTTP_ERROR_STATUS,
    JOB_MARK,
    JOB_PREFIX,
    LOCATION,
    POLL_SECONDS,
    RETRIED_REASONS,
    RETRIED_STATUSES,
    STOP_STATUSES,
)
from scripts.bigquery_receipts.exceptions import StopRun
from scripts.bigquery_receipts.models import EngineMessage
from scripts.bigquery_receipts.types import Row
from scripts.bigquery_results.constants import (
    JOB_TIMEOUT_MS,
    LEGACY_TYPES,
    OK_STATUS,
    OWN_JOB_PATTERN,
    PAGE_ROWS,
    POLL_LIMIT_SECONDS,
    PROJECT_MASK,
    QUERY_CAP,
    RANGE_TYPE,
    RECORD_TYPE,
    REPEATED_MODE,
    RETRIED_JOB_REASONS,
    SCHEMA_FIELD,
    STATEMENT_END,
)
from scripts.bigquery_results.exceptions import SkipCase
from scripts.bigquery_results.models import Engine, Job


def job_id_sha256(ids: list[str]) -> str:
    """SHA-256 of the job IDs, one per line; the IDs themselves are never stored."""
    if not ids:
        raise StopRun("a journal row with no job ID")
    return hashlib.sha256("\n".join(ids).encode()).hexdigest()


def masked(*, engine: Engine, text: str) -> str:
    """The text with the project's name, job IDs and email addresses replaced."""
    found: str = re.sub(EMAIL_PATTERN, EMAIL_MARK, text).replace(engine.project, PROJECT_MASK)
    return re.sub(OWN_JOB_PATTERN, JOB_MARK, found)


def failure(*, engine: Engine, error: EngineMessage, reason: str | None = None) -> Row:
    """A journal error: the API's reason, or `reason`, and the message with names masked."""
    return {"reason": reason or error.reason, "message": masked(engine=engine, text=error.message)}


def request(*, engine: Engine, method: str, path: str, body: Row | None = None) -> tuple[int, Row]:
    """One API call, retried on a server error or rate limit; an access or quota answer stops."""
    status, reply = 0, {}
    for attempt in range(ATTEMPTS):
        status, reply = engine.transport(method=method, path=path, body=body)
        reasons: set[str] = {
            str(item.get("reason")) for item in rows_of(row_of(reply.get("error")).get("errors"))
        }
        if status not in RETRIED_STATUSES and not reasons & RETRIED_REASONS:
            break
        engine.sleep(min(BACKOFF_SECONDS * 2**attempt, BACKOFF_LIMIT_SECONDS))
    if status in STOP_STATUSES or status in RETRIED_STATUSES:
        stated: str = "; ".join(f"{e.reason}: {e.message}" for e in errors_of(reply))
        raise StopRun(f"HTTP {status}, the run stops: {masked(engine=engine, text=stated)}")
    return status, reply


def _query(*, engine: Engine, sql: str, cap: int) -> Row:
    query: Row = {
        "query": sql,
        "useLegacySql": False,
        "useQueryCache": False,
        "maximumBytesBilled": str(cap),
    }
    if engine.dataset is not None:
        query["defaultDataset"] = {"projectId": engine.project, "datasetId": engine.dataset}
    return query


def dry_run(*, engine: Engine, sql: str) -> tuple[list[EngineMessage], int]:
    """A dry run's compile errors, and how many tables it says the statement reads; no job runs."""
    body: Row = {
        "jobReference": {"projectId": engine.project, "location": LOCATION},
        "configuration": {"dryRun": True, "query": _query(engine=engine, sql=sql, cap=0)},
    }
    _, reply = request(
        engine=engine, method="POST", path=f"/projects/{engine.project}/jobs", body=body
    )
    query: Row = row_of(row_of(reply.get("statistics")).get("query"))
    return errors_of(reply), len(items_of(query.get("referencedTables")))


def run_job(*, engine: Engine, sql: str, cap: int) -> Job:
    """Run `sql` as one query job billing at most `cap` bytes; a backend failure runs it again."""
    job: Job | None = None
    for _ in range(ATTEMPTS):
        job = _run_once(engine=engine, sql=sql, cap=cap)
        if not job.errors or job.errors[0].reason not in RETRIED_JOB_REASONS:
            return job
    if job is None:
        raise StopRun("no job ran")
    raise StopRun(f"the backend failed every run: {job.errors[0].reason}")


def failed_job_id(*, engine: Engine, sql: str, error: EngineMessage) -> str:
    """The job ID of one statement whose dry run raised `error`, run once where the dry run was."""
    if STATEMENT_END in sql.strip().removesuffix(STATEMENT_END):
        raise SkipCase(
            f"a script whose dry run failed would run its first statements: {sql[:80]}", 0
        )
    job: Job = run_job(engine=engine, sql=sql, cap=QUERY_CAP)
    if job.bytes_billed:
        raise StopRun(f"stopped: {job.bytes_billed} bytes billed by {sql[:80]}")
    if not job.errors:
        raise StopRun(f"a statement whose dry run failed ran without error: {sql[:80]}")
    if (job.errors[0].reason, job.errors[0].message) != (error.reason, error.message):
        stated: str = masked(engine=engine, text=job.errors[0].message)
        raise StopRun(f"a statement failed otherwise than its dry run: {stated}")
    return job.job_id


def _run_once(*, engine: Engine, sql: str, cap: int) -> Job:
    job_id: str = JOB_PREFIX + uuid.uuid4().hex
    path: str = f"/projects/{engine.project}/jobs"
    body: Row = {
        "jobReference": {"projectId": engine.project, "jobId": job_id, "location": LOCATION},
        "configuration": {
            "query": _query(engine=engine, sql=sql, cap=cap),
            "jobTimeoutMs": JOB_TIMEOUT_MS,
        },
    }
    status, reply = request(engine=engine, method="POST", path=path, body=body)
    if status >= HTTP_ERROR_STATUS:
        stated: str = "; ".join(e.message for e in errors_of(reply))
        raise StopRun(f"jobs.insert answered HTTP {status}: {masked(engine=engine, text=stated)}")
    waited: float = 0.0
    get: str = f"{path}/{job_id}?location={LOCATION}"
    while row_of(reply.get("status")).get("state") != DONE_STATE:
        if waited >= POLL_LIMIT_SECONDS:
            request(
                engine=engine, method="POST", path=f"{path}/{job_id}/cancel?location={LOCATION}"
            )
            raise StopRun(f"a job ran past {POLL_LIMIT_SECONDS:.0f} s and was cancelled")
        engine.sleep(POLL_SECONDS)
        waited += POLL_SECONDS
        _, reply = request(engine=engine, method="GET", path=get)
    query: Row = row_of(row_of(reply.get("statistics")).get("query"))
    if query.get("cacheHit"):
        raise StopRun("a job answered from the query cache")
    affected: object = query.get("numDmlAffectedRows")
    return Job(
        job_id=job_id,
        errors=tuple(errors_of(reply)),
        bytes_billed=count_of(query.get("totalBytesBilled")),
        statement_type=str(query.get("statementType") or ""),
        affected_rows=None if affected is None else count_of(affected),
    )


def type_name(field: Row) -> str:
    """A schema field's GoogleSQL type, such as INT64, ARRAY<STRING> or STRUCT<x INT64>."""
    kind: str = str(field.get("type"))
    kind = LEGACY_TYPES.get(kind, kind)
    if kind == RECORD_TYPE:
        inner: str = ", ".join(
            f"{f.get('name')} {type_name(f)}" for f in rows_of(field.get("fields"))
        )
        kind = f"STRUCT<{inner}>"
    elif kind == RANGE_TYPE:
        kind = f"RANGE<{row_of(field.get('rangeElementType')).get('type')}>"
    if field.get("mode") == REPEATED_MODE:
        kind = f"ARRAY<{kind}>"
    return kind


def _cell(value: object) -> object:
    """A cell as text: a scalar as the API wrote it, an array or struct as its JSON."""
    return value if value is None or isinstance(value, str) else json.dumps(value, sort_keys=True)


def _cells(record: Row) -> list[object]:
    """One API row's cells as text."""
    return [_cell(cell.get("v")) for cell in rows_of(record.get("f"))]


def read_rows(*, engine: Engine, job: Job) -> Row:
    """A succeeded job's columns, its rows as text cells, and the row count the API reported."""
    path: str = f"/projects/{engine.project}/queries/{job.job_id}"
    query: str = f"location={LOCATION}&maxResults={PAGE_ROWS}&formatOptions.useInt64Timestamp=true"
    rows: list[list[object]] = []
    page: Row = {}
    token: str = ""
    while True:
        status, page = request(engine=engine, method="GET", path=f"{path}?{query}{token}")
        if status != OK_STATUS or page.get("jobComplete") is not True or SCHEMA_FIELD not in page:
            raise StopRun(f"a finished job's rows did not read: HTTP {status}")
        rows += [_cells(record) for record in rows_of(page.get("rows"))]
        if not page.get("pageToken"):
            break
        token = f"&pageToken={page['pageToken']}"
    fields: list[Row] = rows_of(row_of(page.get("schema")).get("fields"))
    return {
        "columns": [{"name": f.get("name"), "type": type_name(f)} for f in fields],
        "rows": rows,
        "row_count": count_of(page.get("totalRows")),
    }

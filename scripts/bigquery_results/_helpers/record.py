"""One journal row per pending case: a query's rows or error, or an effect case's outcomes."""

from __future__ import annotations

import datetime
import hashlib
import json
import re
from dataclasses import replace

from scripts.bigquery_receipts._helpers.values import items_of, row_of
from scripts.bigquery_receipts.exceptions import StopRun
from scripts.bigquery_receipts.models import EngineMessage
from scripts.bigquery_receipts.types import Row
from scripts.bigquery_results._helpers.jobs import (
    dry_run,
    failed_job_id,
    failure,
    job_id_sha256,
    read_rows,
    run_job,
)
from scripts.bigquery_results.classes.scratch import Scratch
from scripts.bigquery_results.constants import (
    DEFAULTS_RECORDER,
    DRY_RUN_REASON,
    FAILED,
    MOST_TABLES,
    PROBE_PHASES,
    QUERY_CAP,
    SCHEMA_PATTERN,
    SCRATCH_DEFAULT,
    SETUP_MOST_TABLES,
    SUCCEEDED,
    TABLE_CAP,
    TIME_ZONE_PARAMETER,
    TIME_ZONE_QUERY,
)
from scripts.bigquery_results.exceptions import SkipCase
from scripts.bigquery_results.models import Engine, Job


def now() -> str:
    """The time in UTC, to the second, RFC 3339."""
    return datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")


def _compile_error(*, engine: Engine, errors: list[EngineMessage]) -> Row:
    return failure(engine=engine, error=errors[0], reason=DRY_RUN_REASON)


def query_row(*, engine: Engine, case: Row) -> Row:
    """A query case's journal row: its rows, or the error its dry run or its one run raised."""
    sql: str = str(case["source_sql"])
    row: Row = {
        "key": case["case_reference"],
        "sql_sha256": hashlib.sha256(sql.encode()).hexdigest(),
        "bytes_billed": 0,
    }
    errors, _ = dry_run(engine=engine, sql=sql)
    if errors:
        job_id: str = failed_job_id(engine=engine, sql=sql, error=errors[0])
        return {
            **row,
            "recorded_at": now(),
            "state": FAILED,
            "error": _compile_error(engine=engine, errors=errors),
            "job_id_sha256": job_id_sha256([job_id]),
        }
    job: Job = run_job(engine=engine, sql=sql, cap=QUERY_CAP)
    if job.bytes_billed:
        raise StopRun(f"stopped: {job.bytes_billed} bytes billed by {sql[:80]}")
    row.update(recorded_at=now(), job_id_sha256=job_id_sha256([job.job_id]))
    if job.errors:
        return {**row, "state": FAILED, "error": failure(engine=engine, error=job.errors[0])}
    return {**row, "state": SUCCEEDED, **read_rows(engine=engine, job=job)}


def _statement(*, engine: Engine, sql: str, most: int = MOST_TABLES) -> tuple[Row, str]:
    """One effect statement's outcome and job ID; stops before one reading over `most` tables."""
    errors, tables = dry_run(engine=engine, sql=sql)
    if errors:
        failed: Row = {
            "state": FAILED,
            "bytes_billed": 0,
            "error": _compile_error(engine=engine, errors=errors),
        }
        return failed, failed_job_id(engine=engine, sql=sql, error=errors[0])
    if tables > most:
        raise StopRun(
            f"stopped: {sql[:80]} reads {tables} tables, past the {most} the budget assumes"
        )
    job: Job = run_job(engine=engine, sql=sql, cap=TABLE_CAP * max(1, tables))
    out: Row = {"bytes_billed": job.bytes_billed, "tables_read": tables}
    if job.errors:
        return {
            **out,
            "state": FAILED,
            "error": failure(engine=engine, error=job.errors[0]),
        }, job.job_id
    out.update(state=SUCCEEDED, command=job.statement_type)
    if job.affected_rows is not None:
        out["affected_rows"] = job.affected_rows
    return out, job.job_id


def _readings(*, engine: Engine, probes: list[str]) -> tuple[list[Row], Row | None, int, list[str]]:
    """Each probe's rows, or the first probe's error, the bytes they billed and their job IDs."""
    readings: list[Row] = []
    billed: int = 0
    ids: list[str] = []
    for sql in probes:
        job: Job = run_job(engine=engine, sql=sql, cap=TABLE_CAP * MOST_TABLES)
        ids.append(job.job_id)
        billed += job.bytes_billed
        if job.errors:
            return readings, failure(engine=engine, error=job.errors[0]), billed, ids
        readings.append({**read_rows(engine=engine, job=job), "bytes_billed": job.bytes_billed})
    return readings, None, billed, ids


def effect_row(*, engine: Engine, case: Row) -> tuple[Row, int]:
    """An effect case's journal row and the bytes it billed, run in its own scratch datasets."""
    effect: Row = row_of(case.get("effect"))
    setup: list[str] = [str(sql) for sql in items_of(case.get("setup"))]
    statements: list[str] = [str(sql) for sql in items_of(effect.get("statements"))]
    probes: list[str] = [str(sql) for sql in items_of(effect.get("probes"))]
    sql: str = str(case["source_sql"])
    row: Row = {
        "key": case["case_reference"],
        "sql_sha256": hashlib.sha256(sql.encode()).hexdigest(),
        "recorded_at": now(),
        "bytes_billed": 0,
    }
    ids: list[str] = []
    scratch: Engine = replace(engine, dataset=SCRATCH_DEFAULT)
    schemas: list[str] = re.findall(SCHEMA_PATTERN, "\n".join(setup + statements), re.IGNORECASE)
    billed: int = 0
    try:
        with Scratch(engine=engine, schemas=schemas):
            for text in setup:
                outcome, job_id = _statement(engine=scratch, sql=text, most=SETUP_MOST_TABLES)
                ids.append(job_id)
                billed += int(str(outcome["bytes_billed"]))
                if outcome["state"] != SUCCEEDED:
                    failed: Row = {**row, "bytes_billed": billed, "state": FAILED}
                    return {
                        **failed,
                        "error": outcome["error"],
                        "job_id_sha256": job_id_sha256(ids),
                    }, billed
            row["bytes_billed"] = billed
            before, error, cost, probed = _readings(engine=scratch, probes=probes)
            ids += probed
            billed += cost
            outcomes: list[Row] = []
            after: list[Row] = []
            if error is None:
                for text in statements:
                    outcome, job_id = _statement(engine=scratch, sql=text)
                    ids.append(job_id)
                    outcomes.append(outcome)
                    billed += int(str(outcome["bytes_billed"]))
                after, error, cost, probed = _readings(engine=scratch, probes=probes)
                ids += probed
                billed += cost
    except SkipCase as skip:
        raise SkipCase(str(skip), billed) from None
    if error is not None:
        return {**row, "state": FAILED, "error": error, "job_id_sha256": job_id_sha256(ids)}, billed
    effect_out: Row = {
        "case_hash": case["case_hash"],
        "statements": outcomes,
        "before": before,
        "after": after,
    }
    done: Row = {
        **row,
        "recorded_at": now(),
        "state": SUCCEEDED,
        "job_id_sha256": job_id_sha256(ids),
    }
    return {**done, "effect": effect_out}, billed


def worst_case(case: Row) -> int:
    """The most an effect case may bill: a table's minimum per table each run may read."""
    effect: Row = row_of(case.get("effect"))
    statements: int = len(items_of(effect.get("statements")))
    probes: int = len(PROBE_PHASES) * len(items_of(effect.get("probes")))
    runs: int = len(items_of(case.get("setup"))) + MOST_TABLES * (statements + probes)
    return TABLE_CAP * runs


def session_defaults(*, engine: Engine) -> Row:
    """The session defaults BigQuery's results read: the time zone, from one unbilled job."""
    job: Job = run_job(engine=engine, sql=TIME_ZONE_QUERY, cap=QUERY_CAP)
    if job.errors:
        raise StopRun(f"the time zone query failed: {job.errors[0].message}")
    first: list[object] = items_of(items_of(read_rows(engine=engine, job=job)["rows"])[0])
    parameters: dict[str, str] = {TIME_ZONE_PARAMETER: str(first[0])}
    lines: str = "".join(f"{key}={value}\n" for key, value in sorted(parameters.items()))
    return {
        "format": 1,
        "parameters": parameters,
        "parameters_sha256": hashlib.sha256(lines.encode()).hexdigest(),
        "recorded_at": now(),
        "recorder": DEFAULTS_RECORDER,
    }


def journal_line(row: Row) -> str:
    """A journal line: the row as sorted JSON."""
    return json.dumps(row, sort_keys=True) + "\n"

"""What the BigQuery result recorders send, cap and write."""

from __future__ import annotations

import tempfile
from pathlib import Path

QUERY_CAP: int = 0
TABLE_CAP: int = 10_485_760
MOST_TABLES: int = 2
SETUP_MOST_TABLES: int = 1
PROBE_PHASES: tuple[str, str] = ("before", "after")
DEFAULT_BUDGET: int = 2 * 1024**3
PAGE_ROWS: str = "10000"
JOB_TIMEOUT_MS: str = "60000"
POLL_LIMIT_SECONDS: float = 120.0
RETRIED_JOB_REASONS: frozenset[str] = frozenset(
    {"backendError", "internalError", "rateLimitExceeded", "jobBackendError"}
)
DRY_RUN_REASON: str = "dryRun"
RECORDABLE_REASONS: frozenset[str] = frozenset({"invalidQuery", DRY_RUN_REASON})
SUCCEEDED: str = "SUCCEEDED"
FAILED: str = "FAILED"
SOURCE_DIALECT: str = "bigquery"
PROJECT_MASK: str = "<project>"
SCRATCH_DEFAULT: str = "main"
SCRATCH_LOCK: Path = Path(tempfile.gettempdir()) / "sqlbabel-bigquery-scratch.lock"
SCHEMA_PATTERN: str = r"CREATE SCHEMA (?:IF NOT EXISTS )?`?(\w+)`?"
TIME_ZONE_QUERY: str = "SELECT @@time_zone AS time_zone"
TIME_ZONE_PARAMETER: str = "TIMEZONE"
DEFAULTS_RECORDER: str = (
    "sqlbabel record_bigquery_results over the BigQuery jobs API (GoogleSQL, US multi-region)"
)
OK_STATUS: int = 200
NOT_FOUND_STATUS: int = 404
COMMAND_QUERIES: str = "queries"
COMMAND_EFFECTS: str = "effects"
COMMAND_DEFAULTS: str = "defaults"
PROGRESS_EVERY: int = 50
LEGACY_TYPES: dict[str, str] = {"INTEGER": "INT64", "FLOAT": "FLOAT64", "BOOLEAN": "BOOL"}
DATASET_EXPIRATION_MS: str = "3600000"
STATEMENT_END: str = ";"
SCHEMA_FIELD: str = "schema"
OWN_JOB_PATTERN: str = r"\b(?:sql(?:babel|quack)_[0-9a-f]{32}|script_job_[0-9a-f]{32}_\d+)\b"

RECORD_TYPE: str = "RECORD"
RANGE_TYPE: str = "RANGE"
REPEATED_MODE: str = "REPEATED"
RECORDER_HELP: str = (
    "Record pending BigQuery cases into a journal that `sqlbabel import-bigquery` reads. "
    "`queries PENDING JOURNAL` records each query case; `effects PENDING JOURNAL` each "
    "effect case, in scratch datasets the run makes and drops; `defaults OUT` the session "
    "defaults. The project and key come from GCP_BQ_SANDBOX_PROJECT and "
    "GCP_BQ_SANDBOX_SA_KEY, as for the syntax referee. Every statement is dry-run first; a "
    "dry-run error is its outcome (reason `dryRun`). Otherwise it runs once as a "
    "jobs.insert query job with the query cache off, billing at most 0 bytes (a query case)"
    " or 10 MB per table it reads (an effect case): BigQuery fails a job that would bill "
    "past `maximumBytesBilled`, without charge. Each row carries job_id_sha256, the SHA-256"
    " of the job IDs it ran, so a repeat can be told from a copy of its result. A dry run "
    "names no job, so a single statement whose dry run failed runs once where the dry run "
    "did, and must fail the same way without billing; a script whose dry run failed is not "
    "run, since its earlier statements would, and its case stays unrecorded."
)

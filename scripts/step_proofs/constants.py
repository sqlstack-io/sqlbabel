"""The files a step proof's warehouse run reads and writes."""

from __future__ import annotations

QUERY_SUFFIX: str = ".run.sql"
WRITER_QUERY: str = "writer" + QUERY_SUFFIX
QUERY_PATTERN: str = r"(?:writer|mutation-(?P<mutation>\d+))(?:\.guard-(?P<guard>\d+))?\.run\.sql"
CLICKHOUSE: str = "clickhouse"
CLICKHOUSE_SERVER_NAME: str = "sqlbabel-step-proof"
BIGQUERY: str = "bigquery"
DATABRICKS: str = "databricks"
RUN_ID_PREFIX: str = "step_proof_"
HISTORY_TRIES: int = 6
HISTORY_WAIT_SECONDS: float = 5.0
RESULT_FROM_CACHE: str = "result_from_cache"
RUNS_FILE: str = "runs.jsonl"

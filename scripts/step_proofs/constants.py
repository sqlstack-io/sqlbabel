"""The files a step proof's warehouse run reads and writes."""

from __future__ import annotations

WRITER_QUERY_FILE: str = "writer.run.sql"
WRITER_RESULTS_FILE: str = "writer.jsonl"
MUTATION_QUERY_SUFFIX: str = ".run.sql"
MUTATION_PREFIX: str = "mutation-"
CLICKHOUSE: str = "clickhouse"
CLICKHOUSE_SERVER_NAME: str = "sqlbabel-step-proof"
BIGQUERY: str = "bigquery"
DATABRICKS: str = "databricks"
RUN_ID_PREFIX: str = "step_proof_"

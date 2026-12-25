"""The engines the probe can ask, by name."""

from __future__ import annotations

from collections.abc import Callable

from scripts.relation_name_probe._helpers.local import (
    probe_clickhouse,
    probe_duckdb,
    probe_postgres,
    probe_sqlite,
    probe_sqlserver,
)
from scripts.relation_name_probe._helpers.remote import (
    probe_bigquery,
    probe_databricks,
    probe_snowflake,
)
from scripts.relation_name_probe.models import Probe


def probes() -> dict[str, Callable[[], Probe]]:
    """Each engine's name and the function that connects to it."""
    return {
        "duckdb": probe_duckdb,
        "sqlite": probe_sqlite,
        "postgres": probe_postgres,
        "clickhouse": probe_clickhouse,
        "sqlserver": probe_sqlserver,
        "snowflake": probe_snowflake,
        "bigquery": probe_bigquery,
        "databricks": probe_databricks,
    }

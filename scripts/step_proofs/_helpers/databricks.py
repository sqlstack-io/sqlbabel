"""Running a step proof's queries on the Databricks SQL warehouse the environment names."""

from __future__ import annotations

import json

from scripts.databricks_receipts._helpers.receipts import version_of
from scripts.databricks_receipts._helpers.rows import data_array
from scripts.databricks_receipts.classes.client import Client
from scripts.databricks_receipts.constants import VERSION_QUERY


def databricks_run(*, queries: list[str], client: Client) -> tuple[str, list[str]]:
    """The engine and each query's rows, one JSON array a line, run in order on one warehouse."""
    version: str = str(version_of(client.require(sql=VERSION_QUERY, schema=None))["dbsql_version"])
    return f"Databricks SQL {version}", [_rows(client=client, sql=sql) for sql in queries]


def _rows(*, client: Client, sql: str) -> str:
    """A statement's rows, one JSON array a line."""
    return "".join(
        json.dumps(row) + "\n" for row in data_array(client.require(sql=sql, schema=None))
    )

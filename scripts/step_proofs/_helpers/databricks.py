"""Running a step proof's queries on the Databricks SQL warehouse the environment names."""

from __future__ import annotations

import json

from scripts.databricks_receipts._helpers.receipts import version_of
from scripts.databricks_receipts._helpers.rows import data_array, row_of
from scripts.databricks_receipts.classes.client import Client
from scripts.databricks_receipts.constants import STATE_FAILED, VERSION_QUERY
from scripts.databricks_receipts.types import Row
from scripts.step_proofs._helpers.results import failed


def databricks_run(*, queries: list[str], client: Client) -> tuple[str, list[str]]:
    """The engine and each query's rows, one JSON array a line, or its error line, in order."""
    version: str = str(version_of(client.require(sql=VERSION_QUERY, schema=None))["dbsql_version"])
    return f"Databricks SQL {version}", [_rows(client=client, sql=sql) for sql in queries]


def _rows(*, client: Client, sql: str) -> str:
    """A statement's rows, one JSON array a line, or its error line when the warehouse failed it."""
    reply: Row = client.execute(sql=sql, schema=None)
    status: Row = row_of(reply["status"])
    if status["state"] == STATE_FAILED:
        return failed(str(row_of(status.get("error") or {}).get("message") or ""))
    return "".join(json.dumps(row) + "\n" for row in data_array(reply))

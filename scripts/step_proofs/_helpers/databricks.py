"""Running a step proof's queries on the Databricks SQL warehouse the environment names."""

from __future__ import annotations

import json
import time
import urllib.parse
from collections.abc import Callable

from scripts.databricks_receipts._helpers.receipts import version_of
from scripts.databricks_receipts._helpers.rows import data_array, row_of, rows_of
from scripts.databricks_receipts.classes.client import Client
from scripts.databricks_receipts.constants import (
    HISTORY_PAGE,
    HISTORY_PATH,
    STATE_FAILED,
    VERSION_QUERY,
)
from scripts.databricks_receipts.types import Row
from scripts.step_proofs._helpers.results import failed
from scripts.step_proofs.constants import (
    HISTORY_TRIES,
    HISTORY_WAIT_SECONDS,
    RESULT_FROM_CACHE,
)
from scripts.step_proofs.models import Ran


def databricks_run(*, queries: list[str], client: Client) -> tuple[str, list[Ran]]:
    """The engine and each statement's rows or error line, its ID, and whether a cache served it."""
    version: str = str(version_of(client.require(sql=VERSION_QUERY, schema=None))["dbsql_version"])
    replies: list[Row] = [client.execute(sql=sql, schema=None) for sql in queries]
    ids: list[str] = [str(reply.get("statement_id") or "") for reply in replies]
    cached: dict[str, bool] = from_cache(client=client, statement_ids=[i for i in ids if i])
    return f"Databricks SQL {version}", [
        Ran(text=_rows(reply), id=i, cached=cached.get(i))
        for reply, i in zip(replies, ids, strict=True)
    ]


def from_cache(
    *, client: Client, statement_ids: list[str], sleep: Callable[[float], None] = time.sleep
) -> dict[str, bool]:
    """Whether the result cache answered each statement history lists, asking until it lists all."""
    found: dict[str, bool] = {}
    for _ in range(HISTORY_TRIES):
        missing: list[str] = [i for i in statement_ids if i not in found]
        for start in range(0, len(missing), HISTORY_PAGE):
            query: str = urllib.parse.urlencode(
                [("include_metrics", "true"), ("max_results", HISTORY_PAGE)]
                + [("filter_by.statement_ids", i) for i in missing[start : start + HISTORY_PAGE]]
            )
            reply: Row = client._call(method="GET", path=f"{HISTORY_PATH}?{query}")
            for row in rows_of(reply.get("res", [])):
                metrics: Row = row_of(row_of(row).get("metrics"))
                if RESULT_FROM_CACHE in metrics:
                    found[str(row_of(row)["query_id"])] = bool(metrics[RESULT_FROM_CACHE])
        if all(i in found for i in statement_ids):
            break
        sleep(HISTORY_WAIT_SECONDS)
    return found


def _rows(reply: Row) -> str:
    """A statement's rows, one JSON array a line, or its error line when the warehouse failed it."""
    status: Row = row_of(reply["status"])
    if status["state"] == STATE_FAILED:
        return failed(str(row_of(status.get("error") or {}).get("message") or ""))
    return "".join(json.dumps(row) + "\n" for row in data_array(reply))

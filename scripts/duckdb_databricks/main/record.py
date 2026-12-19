"""Choose the lossless result transport for Databricks translation journals."""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

from scripts.databricks_receipts.constants import STATE_SUCCEEDED
from scripts.databricks_receipts.exceptions import RefereeError
from scripts.duckdb_databricks.constants import ARROW_STREAM, TEMPORAL


def record_result(
    *, result: dict[str, Any], read_arrow: Callable[[], dict[str, Any]]
) -> dict[str, Any]:
    """Reread temporal output with Arrow even when JSON shows only NULLs or whole seconds."""
    if result["state"] != STATE_SUCCEEDED:
        return result
    temporal: bool = any(
        TEMPORAL.search(column["type_name"]) or TEMPORAL.search(column["type_text"])
        for column in result["columns"]
    )
    if not temporal:
        return result
    recorded: dict[str, Any] = read_arrow()
    if recorded.get("result_format") != ARROW_STREAM:
        raise RefereeError("Temporal results require ARROW_STREAM")
    return recorded

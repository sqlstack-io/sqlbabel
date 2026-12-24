"""Running a step proof's queries on the pinned ClickHouse image."""

from __future__ import annotations

from collections.abc import Callable

from scripts.clickhouse_receipts.classes.client import Client
from scripts.clickhouse_receipts.classes.server import Server
from scripts.clickhouse_receipts.constants import ENGINE_BUILD
from scripts.step_proofs.constants import CLICKHOUSE_SERVER_NAME


def clickhouse_run(*, queries: list[str], run: Callable[..., str]) -> tuple[str, list[str]]:
    """The engine and each query's result text, run in order on one fresh pinned server."""
    server: Server = Server(CLICKHOUSE_SERVER_NAME)
    client: Client = server.start()
    try:
        return f"ClickHouse {ENGINE_BUILD}", [run(client=client, sql=query) for query in queries]
    finally:
        server.remove()

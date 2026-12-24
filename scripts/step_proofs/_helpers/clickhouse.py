"""Running a step proof's queries on the pinned ClickHouse image."""

from __future__ import annotations

from scripts.clickhouse_receipts.classes.client import Client
from scripts.clickhouse_receipts.classes.server import Server
from scripts.clickhouse_receipts.constants import ENGINE_BUILD
from scripts.clickhouse_receipts.models import Reply
from scripts.step_proofs._helpers.results import failed
from scripts.step_proofs.constants import CLICKHOUSE_SERVER_NAME
from scripts.step_proofs.models import Ran


def clickhouse_run(*, queries: list[str]) -> tuple[str, list[Ran]]:
    """The engine and each query's result text or error line, in order on one fresh server."""
    server: Server = Server(CLICKHOUSE_SERVER_NAME)
    client: Client = server.start()
    try:
        return f"ClickHouse {ENGINE_BUILD}", [_ran(client=client, sql=sql) for sql in queries]
    finally:
        server.remove()


def _ran(*, client: Client, sql: str) -> Ran:
    """A query on the local server, which names no run and keeps no query cache."""
    reply: Reply = client.send(sql=sql)
    return Ran(text=reply.message if reply.ok else failed(reply.message), cached=False)

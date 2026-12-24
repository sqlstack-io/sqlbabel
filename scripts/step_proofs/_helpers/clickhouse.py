"""Running a step proof's queries on the pinned ClickHouse image."""

from __future__ import annotations

from scripts.clickhouse_receipts.classes.client import Client
from scripts.clickhouse_receipts.classes.server import Server
from scripts.clickhouse_receipts.constants import ENGINE_BUILD
from scripts.clickhouse_receipts.models import Reply
from scripts.step_proofs._helpers.results import failed
from scripts.step_proofs.constants import CLICKHOUSE_SERVER_NAME


def clickhouse_run(*, queries: list[str]) -> tuple[str, list[str]]:
    """The engine and each query's result text or error line, in order on one fresh server."""
    server: Server = Server(CLICKHOUSE_SERVER_NAME)
    client: Client = server.start()
    try:
        return f"ClickHouse {ENGINE_BUILD}", [_result(client=client, sql=sql) for sql in queries]
    finally:
        server.remove()


def _result(*, client: Client, sql: str) -> str:
    reply: Reply = client.send(sql=sql)
    return reply.message if reply.ok else failed(reply.message)

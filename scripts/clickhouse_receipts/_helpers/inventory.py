"""What exists on the server outside the case database, and dropping what a case left behind."""

from __future__ import annotations

from scripts.clickhouse_receipts.classes.client import Client
from scripts.clickhouse_receipts.classes.server import Server
from scripts.clickhouse_receipts.constants import (
    CLEANUP_PASSES,
    DROP_ORDER,
    DROPS,
    INVENTORY_SQL,
    USER_FILE_KIND,
    WILDCARD_TABLE,
)
from scripts.clickhouse_receipts.exceptions import RefereeError
from scripts.clickhouse_receipts.types import Row

type Entry = tuple[str, str, str, str]


def quoted(name: str) -> str:
    """A name as a back-quoted identifier."""
    return "`" + name.replace("\\", "\\\\").replace("`", "\\`") + "`"


def inventory(client: Client) -> set[Entry]:
    """Every database, table, access entity, function, collection, workload and user file."""
    rows: list[Row] = client.rows(sql=INVENTORY_SQL)
    return {(str(r["kind"]), str(r["name"]), str(r["db"]), str(r["tbl"])) for r in rows}


def drop_text(entry: Entry) -> str:
    """The statement that drops one entry."""
    kind, name, database, table = entry
    return DROPS[kind].format(
        name=quoted(name),
        db=quoted(database),
        tbl=WILDCARD_TABLE if table in ("", WILDCARD_TABLE) else quoted(table),
    )


def restore(*, server: Server, database: str, baseline: set[Entry]) -> bool:
    """Drop the case database and all a case added; False when only a new container restores it."""
    client: Client = server.current()
    try:
        client.require(sql=f"DROP DATABASE IF EXISTS {database} SYNC")
        for _ in range(CLEANUP_PASSES):
            now: set[Entry] = inventory(client)
            if baseline - now:
                return False
            added: list[Entry] = sorted(
                now - baseline,
                key=lambda entry: (
                    DROP_ORDER.index(entry[0]) if entry[0] in DROP_ORDER else len(DROP_ORDER)
                ),
            )
            if not added:
                return True
            for entry in added:
                if entry[0] == USER_FILE_KIND:
                    server.remove_user_file(entry[1])
                else:
                    client.send(sql=drop_text(entry))
    except RefereeError:
        return False
    return False

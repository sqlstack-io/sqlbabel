"""What exists cluster-wide outside one transaction, and dropping what a case left behind."""

from __future__ import annotations

from scripts.postgres_receipts.classes.client import Client
from scripts.postgres_receipts.classes.server import Server
from scripts.postgres_receipts.constants import (
    CLEANUP_PASSES,
    DATABASE_KIND,
    DROP_DATABASE,
    INVENTORY_SQL,
    MAINTENANCE_DATABASE,
    RESET_SYSTEM,
    SYSTEM_SETTING_KIND,
    THROWAWAY_DATABASE,
    USER_OBJECTS_SQL,
)
from scripts.postgres_receipts.exceptions import RefereeError
from scripts.postgres_receipts.types import Entry


def quoted(name: str) -> str:
    """A name as a double-quoted identifier."""
    return '"' + name.replace('"', '""') + '"'


def inventory(client: Client) -> set[Entry]:
    """Every database, tablespace, role, subscription, slot, prepared xact and ALTER SYSTEM."""
    return {(str(kind), str(name)) for kind, name in client.require(INVENTORY_SQL)}


def committed_objects(server: Server) -> bool:
    """Whether a case committed an object into the maintenance database, where cases roll back."""
    client: Client = server.connect(database=MAINTENANCE_DATABASE, session={})
    try:
        return bool(client.require(USER_OBJECTS_SQL))
    finally:
        client.close()


def restore(*, server: Server, baseline: set[Entry]) -> bool:
    """Drop the throwaway database and what a case added; False when only a new container can."""
    client: Client = server.current()
    try:
        client.require(DROP_DATABASE.format(name=THROWAWAY_DATABASE))
        if committed_objects(server):
            return False
        for _ in range(CLEANUP_PASSES):
            now: set[Entry] = inventory(client)
            if now == baseline:
                return True
            if baseline - now:
                return False
            for kind, name in sorted(now - baseline):
                if kind == DATABASE_KIND:
                    client.require(DROP_DATABASE.format(name=quoted(name)))
                elif kind == SYSTEM_SETTING_KIND:
                    client.require(RESET_SYSTEM)
                else:
                    return False
    except RefereeError:
        return False
    return False

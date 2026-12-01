"""Judge one case: its parse-only check, then its text run in its capture with its session."""

from __future__ import annotations

from typing import cast

from scripts.postgres_receipts._helpers.checks import check_text, parser_check
from scripts.postgres_receipts._helpers.phases import decide, refused
from scripts.postgres_receipts.classes.client import Client
from scripts.postgres_receipts.classes.server import Server
from scripts.postgres_receipts.constants import (
    BEGIN,
    CAPTURE_AUTOCOMMIT,
    CREATE_DATABASE,
    MAINTENANCE_DATABASE,
    ROLLBACK,
    THROWAWAY_DATABASE,
    UNDECIDED_LOST,
    UNDECIDED_SETUP,
)
from scripts.postgres_receipts.exceptions import RefereeError, ServerLost
from scripts.postgres_receipts.models import Failure, Observation, Undecided
from scripts.postgres_receipts.types import Row


def literal(value: str) -> str:
    """A value as a single-quoted SQL string."""
    return "'" + value.replace("'", "''") + "'"


def parse_only(*, client: Client, check: str, sql: str, session: dict[str, str]) -> Failure | None:
    """The check run in a rolled-back transaction under the case's session: its error, or None."""
    client.require(BEGIN)
    try:
        for name, value in sorted(session.items()):
            client.require(f"SELECT set_config({literal(name)}, {literal(value)}, true)")
        return client.run(check_text(check=check, sql=sql))
    finally:
        client.require(ROLLBACK)


def session_of(case: Row) -> dict[str, str]:
    """The case's session parameters as text."""
    return {str(k): str(v) for k, v in cast("dict[str, object]", case["session"]).items()}


def execute(*, server: Server, case: Row) -> Failure | None:
    """The case's setup and text in its capture: the first error of its text, or None."""
    autocommit: bool = case["capture"] == CAPTURE_AUTOCOMMIT
    database: str = MAINTENANCE_DATABASE
    if autocommit:
        server.current().require(CREATE_DATABASE.format(name=THROWAWAY_DATABASE))
        database = THROWAWAY_DATABASE
    client: Client = server.connect(database=database, session=session_of(case))
    try:
        if not autocommit:
            client.require(BEGIN)
        for text in cast("list[str]", case["setup"]):
            failed: Failure | None = client.run(str(text))
            if failed is not None:
                raise RefereeError(UNDECIDED_SETUP.format(message=failed.message[:300]))
        return client.run(str(case["sql"]))
    finally:
        client.close()


def observe(*, server: Server, case: Row) -> tuple[Observation | Undecided, Row]:
    """The case's phase and the answers that establish it."""
    sql: str = str(case["sql"])
    check: str = parser_check(sql)
    try:
        refusal: Failure | None = parse_only(
            client=server.current(), check=check, sql=sql, session=session_of(case)
        )
        failure: Failure | None = None
        if not refused(refusal):
            failure = execute(server=server, case=case)
    except ServerLost as error:
        return Undecided(f"{UNDECIDED_LOST}: {error}"), {}
    except RefereeError as error:
        return Undecided(str(error)), {}
    evidence: Row = {
        "parser_check": check,
        "parse_only": None if refusal is None else refusal.__dict__,
        "execution": None if failure is None else failure.__dict__,
    }
    return decide(check=check, refusal=refusal, failure=failure), evidence

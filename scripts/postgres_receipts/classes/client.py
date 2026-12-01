"""One libpq connection to one database with a case's session, sending text as psql does."""

from __future__ import annotations

from psycopg import pq
from psycopg.conninfo import make_conninfo
from psycopg.pq.abc import PGconn, PGresult

from scripts.postgres_receipts.constants import (
    BACKSLASH,
    CLIENT_ENCODING,
    CONNECT_SECONDS,
    PORT,
    ROW_STATUSES,
    USER,
)
from scripts.postgres_receipts.exceptions import RefereeError, ServerLost
from scripts.postgres_receipts.models import Failure


def option_value(value: str) -> str:
    """A setting's value as libpq's `options` reads it: spaces and backslashes escaped."""
    return value.replace(BACKSLASH, BACKSLASH * 2).replace(" ", BACKSLASH + " ")


def session_options(session: dict[str, str]) -> str:
    """The `-c name=value` options that set every session parameter at connection start."""
    return " ".join(f"-c {name}={option_value(value)}" for name, value in sorted(session.items()))


def _text(value: bytes | None) -> str | None:
    """A diagnostic field as text."""
    return None if value is None else value.decode(errors="replace")


def _row(*, result: PGresult, row: int) -> tuple[str | None, ...]:
    """One result row's values as text."""
    return tuple(_text(result.get_value(row, column)) for column in range(result.nfields))


def _succeeded(result: PGresult) -> bool:
    """Whether a result is rows, a completed command or an empty query."""
    return pq.ExecStatus(result.status).name in ROW_STATUSES


class Client:
    """A blocking libpq connection in autocommit; each text is sent as one simple query."""

    def __init__(self, *, host: str, database: str, session: dict[str, str]) -> None:
        conninfo: str = make_conninfo(
            host=host,
            port=PORT,
            user=USER,
            dbname=database,
            connect_timeout=CONNECT_SECONDS,
            client_encoding=CLIENT_ENCODING,
            options=session_options(session),
        )
        self.pgconn: PGconn = pq.PGconn.connect(conninfo.encode())
        if self.pgconn.status != pq.ConnStatus.OK:
            message: str = _text(self.pgconn.error_message) or ""
            self.pgconn.finish()
            raise ServerLost(f"could not connect to {database}: {message.strip()}")

    def _drain_copy(self) -> None:
        """Read a COPY TO STDOUT to its end."""
        while True:
            size, _ = self.pgconn.get_copy_data(0)
            if size == -1:
                return
            if size < -1:
                raise ServerLost(_text(self.pgconn.error_message) or "COPY failed")

    def run(self, sql: str) -> Failure | None:
        """Send the text; the first error the server answers with, or None when all of it ran."""
        try:
            self.pgconn.send_query(sql.encode())
        except Exception as error:
            raise ServerLost(f"{type(error).__name__}: {error}") from error
        failure: Failure | None = None
        lost: str | None = None
        while (result := self.pgconn.get_result()) is not None:
            if result.status == pq.ExecStatus.COPY_OUT:
                self._drain_copy()
            elif result.status == pq.ExecStatus.COPY_IN:
                self.pgconn.put_copy_end()
            elif not _succeeded(result) and failure is None:
                sqlstate: str | None = _text(result.error_field(pq.DiagnosticField.SQLSTATE))
                primary: str | None = _text(result.error_field(pq.DiagnosticField.MESSAGE_PRIMARY))
                if sqlstate is None:
                    lost = _text(result.error_message) or str(result.status)
                else:
                    failure = Failure(sqlstate=sqlstate, message=primary or "")
            result.clear()
        if failure is None and (lost is not None or self.pgconn.status != pq.ConnStatus.OK):
            raise ServerLost(lost or "the connection broke")
        return failure

    def require(self, sql: str) -> list[tuple[str | None, ...]]:
        """The rows of a statement that must succeed, such as setup or cleanup, as text."""
        try:
            self.pgconn.send_query(sql.encode())
        except Exception as error:
            raise ServerLost(f"{type(error).__name__}: {error}") from error
        rows: list[tuple[str | None, ...]] = []
        problem: str | None = None
        while (result := self.pgconn.get_result()) is not None:
            if not _succeeded(result):
                problem = problem or _text(result.error_message) or str(result.status)
            else:
                rows = [_row(result=result, row=row) for row in range(result.ntuples)]
            result.clear()
        if problem is not None:
            raise RefereeError(f"{sql[:200]!r} failed: {problem.strip()[:500]}")
        return rows

    def close(self) -> None:
        """Close the connection."""
        self.pgconn.finish()

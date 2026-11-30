"""The server's HTTP interface: one request per statement, read to the end within a deadline."""

from __future__ import annotations

import http.client
import json
import re
import time
import urllib.parse
import uuid

from scripts.clickhouse_receipts.constants import (
    BODY_TAIL,
    CODE_IN_MESSAGE,
    EXCEPTION_CODE_HEADER,
    EXCEPTION_MARK,
    EXCEPTION_TAG_HEADER,
    KILL_SECONDS,
    KILL_SQL,
    MESSAGE_TIMEOUT,
    READ_CHUNK,
    SERVICE_SECONDS,
)
from scripts.clickhouse_receipts.exceptions import RefereeError, ServerLost
from scripts.clickhouse_receipts.models import Reply
from scripts.clickhouse_receipts.types import Row


def escaped(text: str) -> str:
    """`text` as the value of a String query parameter, which the server reads as escaped text."""
    return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "\\r")


def code_of(*, header: str | None, message: str) -> int | None:
    """The exception code the reply's header names, or the first `Code: N.` of its message."""
    if header and header.isdigit():
        return int(header)
    found: re.Match[str] | None = CODE_IN_MESSAGE.search(message)
    return int(found.group(1)) if found else None


def streamed_exception(*, tag: str | None, tail: str) -> str | None:
    """The message of an exception the server wrote after the result had started, if any."""
    if not tag:
        return None
    mark: str = re.escape(EXCEPTION_MARK)
    marked: str = re.escape(tag)
    pattern: str = rf"{mark}\r?\n{marked}\r?\n(.*)\r?\n\d+ {marked}\r?\n{mark}"
    found: re.Match[str] | None = re.search(pattern, tail, re.DOTALL)
    return found.group(1).strip() if found else None


class Client:
    """One server address; every request is a fresh connection, so no state carries between them."""

    def __init__(self, *, host: str, port: int) -> None:
        self.host: str = host
        self.port: int = port

    def send(
        self,
        *,
        sql: str,
        database: str | None = None,
        params: Row | None = None,
        seconds: float = SERVICE_SECONDS,
    ) -> Reply:
        """The reply to one statement sent as the body; one outlasting `seconds` is killed."""
        query_id: str = str(uuid.uuid4())
        arguments: Row = {"query_id": query_id, **(params or {})}
        if database is not None:
            arguments["database"] = database
        path: str = "/?" + urllib.parse.urlencode(arguments)
        deadline: float = time.monotonic() + seconds
        connection: http.client.HTTPConnection = http.client.HTTPConnection(
            self.host, self.port, timeout=seconds
        )
        try:
            connection.request("POST", path, body=sql.encode())
            response: http.client.HTTPResponse = connection.getresponse()
            tail: bytes = b""
            while True:
                remaining: float = deadline - time.monotonic()
                if remaining <= 0:
                    raise TimeoutError
                if connection.sock is not None:
                    connection.sock.settimeout(remaining)
                chunk: bytes = response.read1(READ_CHUNK)
                if not chunk:
                    break
                tail = (tail + chunk)[-BODY_TAIL:]
        except TimeoutError:
            connection.close()
            self.kill(query_id=query_id)
            return Reply(
                ok=False,
                code=None,
                message=MESSAGE_TIMEOUT.format(seconds=seconds),
                timed_out=True,
                query_id=query_id,
            )
        except (ConnectionError, http.client.HTTPException, OSError) as error:
            raise ServerLost(f"{type(error).__name__}: {error}") from error
        finally:
            connection.close()
        text: str = tail.decode(errors="replace")
        if response.status != http.client.OK:
            message: str = text.strip()
            return Reply(
                ok=False,
                code=code_of(header=response.getheader(EXCEPTION_CODE_HEADER), message=message),
                message=message,
                query_id=query_id,
            )
        late: str | None = streamed_exception(
            tag=response.getheader(EXCEPTION_TAG_HEADER), tail=text
        )
        if late is not None:
            return Reply(
                ok=False, code=code_of(header=None, message=late), message=late, query_id=query_id
            )
        return Reply(ok=True, code=None, message=text, query_id=query_id)

    def require(self, *, sql: str, database: str | None = None, params: Row | None = None) -> str:
        """The result text of a statement that must succeed, such as setup or cleanup."""
        reply: Reply = self.send(sql=sql, database=database, params=params)
        if not reply.ok:
            raise RefereeError(f"{sql[:200]!r} failed: {reply.message[:500]}")
        return reply.message

    def rows(self, *, sql: str, params: Row | None = None) -> list[Row]:
        """The JSONEachRow result of a statement that must succeed."""
        text: str = self.require(sql=sql, params=params)
        return [json.loads(line) for line in text.splitlines() if line.strip()]

    def kill(self, *, query_id: str) -> None:
        """Kill a query that outlived its deadline; a server that cannot is lost."""
        reply: Reply = self.send(sql=KILL_SQL, params={"param_id": query_id}, seconds=KILL_SECONDS)
        if not reply.ok:
            raise ServerLost(f"query {query_id} outlived its deadline and could not be killed")

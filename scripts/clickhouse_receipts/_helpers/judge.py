"""Judge one case in a database of its own: parse it alone, run it, and read how it ended."""

from __future__ import annotations

import dataclasses

from scripts.clickhouse_receipts.classes.client import Client, escaped
from scripts.clickhouse_receipts.constants import (
    ACCEPTED,
    ADDRESS,
    ADDRESS_MASK,
    BASIS_BEFORE_START,
    BASIS_RAN,
    BASIS_STATEMENTS,
    BASIS_SYNTAX,
    BASIS_TIMEOUT,
    BASIS_UNSUPPORTED,
    BASIS_WHILE_PROCESSING,
    BEFORE_START,
    CASE_DATABASE,
    CASE_DATABASE_MASK,
    CASE_SECONDS,
    FLUSH_SQL,
    HOST_MASK,
    IP_ADDRESS,
    IP_ADDRESS_MASK,
    LOG_SQL,
    MESSAGE_ELLIPSIS,
    MESSAGE_LIMIT,
    MESSAGE_TIMEOUT,
    MULTI_STATEMENT,
    NO_QUERY_KIND,
    PROBE_PARAMETER,
    PROBE_SQL,
    RUNTIME_ERROR,
    SEMANTIC_ERROR,
    STATEMENT_END,
    SYNTAX_ERROR,
    SYNTAX_ERROR_CODE,
    TIMEOUT_CODE,
    UNDECIDED_LOG_CODE,
    UNDECIDED_LOG_TYPE,
    UNDECIDED_LOST,
    UNDECIDED_NO_ANSWER,
    UNDECIDED_NO_CODE,
    UNDECIDED_NO_LOG,
    UNDECIDED_PROBE_PARSED,
    UNDECIDED_PROBE_REFUSED,
    UNDECIDED_SETUP,
    UNSUPPORTED_CODES,
    UNSUPPORTED_FEATURE,
    URL,
    URL_MASK,
    WHILE_PROCESSING,
)
from scripts.clickhouse_receipts.exceptions import RefereeError, ServerLost
from scripts.clickhouse_receipts.models import Logged, Observation, Reply, Undecided
from scripts.clickhouse_receipts.types import Row

MAX_STATEMENTS: int = 32


def engine_code(code: int) -> str:
    """A ClickHouse error code as the five-digit code a receipt carries: 62 is `00062`."""
    return f"{code:05d}"


def name_of(*, code: int | None, names: dict[int, str]) -> str:
    """The server's name for an error code, from errorCodeToName."""
    return names.get(code or 0, f"code {code}")


def decide(
    *, probe: Reply, execution: Reply, logged: Logged | None, names: dict[int, str]
) -> Observation | Undecided:
    """The phase the probe, the execution and its query_log row establish, or why none does.

    Syntax needs three things to agree: formatQuery refused the text, execution raised the same
    code, and query_log shows no statement kind, so no AST existed. Every phase after parsing needs
    formatQuery to have parsed the text; query_log then says whether execution failed before the
    query started (semantic) or while it ran (runtime).
    """
    if not probe.ok and (probe.timed_out or probe.code is None):
        return Undecided(UNDECIDED_NO_ANSWER.format(message=probe.message[:200]))
    probe_name: str = name_of(code=probe.code, names=names)
    if execution.ok or execution.timed_out:
        if not probe.ok:
            ran: str = "ran to completion" if execution.ok else "ran until the deadline"
            return Undecided(
                UNDECIDED_PROBE_REFUSED.format(
                    probe=probe_name, probe_code=probe.code, execution=ran
                )
            )
        if execution.ok:
            return Observation(ACCEPTED, BASIS_RAN, None, None, None)
        return Observation(
            RUNTIME_ERROR,
            BASIS_TIMEOUT.format(seconds=CASE_SECONDS),
            TIMEOUT_CODE,
            None,
            MESSAGE_TIMEOUT.format(seconds=CASE_SECONDS),
        )
    code: int | None = execution.code
    if code is None:
        return Undecided(UNDECIDED_NO_CODE.format(message=execution.message[:200]))
    name: str = name_of(code=code, names=names)
    if not probe.ok:
        if (
            logged is not None
            and logged.query_kind == NO_QUERY_KIND
            and logged.log_type == BEFORE_START
            and logged.exception_code == code == probe.code
        ):
            return Observation(
                SYNTAX_ERROR,
                BASIS_SYNTAX.format(name=name, code=code, kind=logged.query_kind),
                engine_code(code),
                engine_code(code),
                execution.message,
            )
        if logged is None:
            execution_text: str = f"raised code {code} with no query_log row"
        elif logged.query_kind != NO_QUERY_KIND:
            execution_text = (
                f"parsed it (query_log query_kind {logged.query_kind}) and raised {name}"
            )
        else:
            execution_text = f"raised {name} ({logged.log_type})"
        return Undecided(
            UNDECIDED_PROBE_REFUSED.format(
                probe=probe_name, probe_code=probe.code, execution=execution_text
            )
        )
    if code == SYNTAX_ERROR_CODE and logged is not None and logged.query_kind == NO_QUERY_KIND:
        return Undecided(UNDECIDED_PROBE_PARSED.format(name=name))
    if name in UNSUPPORTED_CODES:
        return Observation(
            UNSUPPORTED_FEATURE,
            BASIS_UNSUPPORTED.format(name=name, code=code),
            engine_code(code),
            None,
            execution.message,
        )
    if logged is None:
        return Undecided(UNDECIDED_NO_LOG.format(code=code))
    if logged.exception_code != code:
        return Undecided(UNDECIDED_LOG_CODE.format(code=code, logged=logged.exception_code))
    if logged.log_type not in (BEFORE_START, WHILE_PROCESSING):
        return Undecided(UNDECIDED_LOG_TYPE.format(code=code, log_type=logged.log_type))
    later: bool = logged.log_type == WHILE_PROCESSING
    return Observation(
        RUNTIME_ERROR if later else SEMANTIC_ERROR,
        (BASIS_WHILE_PROCESSING if later else BASIS_BEFORE_START).format(
            name=name, code=code, kind=logged.query_kind, log_type=logged.log_type
        ),
        engine_code(code),
        None,
        execution.message,
    )


def published(*, message: str | None, hostname: str) -> str | None:
    """The message as a receipt carries it: one line, no case database, host, URL or address."""
    if message is None:
        return None
    text: str = " ".join(message.split())
    if hostname:
        text = text.replace(hostname, HOST_MASK)
    text = URL.sub(URL_MASK, text)
    text = IP_ADDRESS.sub(IP_ADDRESS_MASK, ADDRESS.sub(ADDRESS_MASK, text))
    text = CASE_DATABASE.sub(CASE_DATABASE_MASK, text)
    if len(text) > MESSAGE_LIMIT:
        text = text[:MESSAGE_LIMIT] + MESSAGE_ELLIPSIS
    return text


def statement_end(probe: Reply, text: str) -> int | None:
    """The byte offset of the `;` ending the first statement, when the probe says it found one."""
    if probe.ok:
        return None
    found = MULTI_STATEMENT.match(probe.message)
    if found is None:
        return None
    end: int = int(found.group(1)) - 1
    data: bytes = text.encode()
    return end if data[end : end + 1] == STATEMENT_END.encode() else None


def probe_of(*, client: Client, text: str) -> Reply:
    """formatQuery of the text: the server's parser run on it, with nothing executed."""
    return client.send(sql=PROBE_SQL, params={PROBE_PARAMETER: escaped(text)})


def statements_of(*, client: Client, sql: str) -> list[tuple[str, Reply]]:
    """The case's statements, each with its own probe, split only where the probe found an end."""
    pieces: list[tuple[str, Reply]] = []
    rest: str = sql
    while len(pieces) < MAX_STATEMENTS:
        probe: Reply = probe_of(client=client, text=rest)
        end: int | None = statement_end(probe, rest)
        if end is None:
            pieces.append((rest, probe))
            return pieces
        data: bytes = rest.encode()
        head: str = data[:end].decode()
        pieces.append((head, probe_of(client=client, text=head)))
        rest = data[end + 1 :].decode()
    raise RefereeError(f"more than {MAX_STATEMENTS} statements in {sql[:200]!r}")


def logged_of(*, client: Client, query_id: str) -> Logged | None:
    """The query_log row of a finished query, after flushing the log, or none when it has none."""
    client.require(sql=FLUSH_SQL)
    rows: list[Row] = client.rows(sql=LOG_SQL, params={"param_id": query_id})
    if len(rows) != 1:
        return None
    row: Row = rows[0]
    return Logged(
        log_type=str(row["type"]),
        exception_code=int(str(row["exception_code"])),
        query_kind=str(row["query_kind"]),
    )


def reply_record(reply: Reply) -> Row:
    """What the raw record keeps of a reply: the error in full, a result only by its length."""
    record: Row = dataclasses.asdict(reply)
    if reply.ok:
        record["message"] = reply.message[:200]
        record["result_characters"] = len(reply.message)
    return record


def execute(
    *, client: Client, text: str, probe: Reply, database: str, names: dict[int, str]
) -> tuple[Observation | Undecided, Row]:
    """One statement run in the case database, judged with its probe and its query_log row."""
    execution: Reply = client.send(sql=text, database=database, seconds=CASE_SECONDS)
    logged: Logged | None = None
    if not execution.ok and not execution.timed_out:
        logged = logged_of(client=client, query_id=execution.query_id)
    found: Observation | Undecided = decide(
        probe=probe, execution=execution, logged=logged, names=names
    )
    if isinstance(found, Observation):
        found = dataclasses.replace(found, query_id=execution.query_id)
    record: Row = {
        "sql": text,
        "probe": reply_record(probe),
        "execution": reply_record(execution),
        "logged": None if logged is None else dataclasses.asdict(logged),
    }
    return found, record


def observe(
    *, client: Client, sql: str, setup: list[str], database: str, names: dict[int, str]
) -> tuple[Observation | Undecided, Row]:
    """The case's phase in a new database holding only its setup, and the evidence for it."""
    try:
        client.require(sql=f"CREATE DATABASE {database}")
        for text in setup:
            client.require(sql=text, database=database)
    except RefereeError as error:
        return Undecided(UNDECIDED_SETUP.format(message=str(error)[:300])), {}
    try:
        pieces: list[tuple[str, Reply]] = statements_of(client=client, sql=sql)
        refused: list[int] = [index for index, (_, probe) in enumerate(pieces) if not probe.ok]
        chosen: list[int] = refused[:1] or list(range(len(pieces)))
        evidence: list[Row] = []
        found: Observation | Undecided = Undecided(UNDECIDED_LOST)
        for index in chosen:
            text, probe = pieces[index]
            found, record = execute(
                client=client, text=text, probe=probe, database=database, names=names
            )
            evidence.append(record)
            if not (isinstance(found, Observation) and found.phase == ACCEPTED):
                break
    except ServerLost as error:
        return Undecided(f"{UNDECIDED_LOST}: {error}"), {}
    if isinstance(found, Observation) and len(pieces) > 1:
        found = dataclasses.replace(
            found,
            basis=found.basis + BASIS_STATEMENTS.format(count=len(pieces), index=index + 1),
        )
    return found, {"statements": len(pieces), "evidence": evidence}

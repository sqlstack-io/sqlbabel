"""A fake warehouse session and helpers for recorder tests."""

from __future__ import annotations

import hashlib
import json
import re
from collections.abc import Sequence
from dataclasses import replace
from decimal import Decimal
from pathlib import Path
from typing import cast

import pyarrow as pa

from sqlbabel_record.pending.main.load_pending import load_pending
from sqlbabel_record.recording.exceptions import RecorderError, StatementNotRecordableError
from sqlbabel_record.recording.main.record_pending import record_pending
from sqlbabel_record.recording.main.record_session_defaults import record_session_defaults
from sqlbabel_record.recording.models import (
    ColumnDescription,
    PendingCase,
    RecordSummary,
    StatementResult,
    WarehouseFailure,
)
from sqlbabel_record.recording.types import SessionParameters, WarehouseSession
from tests.unit.recorder.src.sqlbabel_record.pending.helpers import CASE_HASH, PENDING_FILE
from tests.unit.recorder.src.sqlbabel_record.recording._test_types import RecordedFile

_COLUMNS: tuple[ColumnDescription, ...] = (
    ColumnDescription("ORDINAL", 0, "FIXED", 1, 0, None, False),
    ColumnDescription("VALUE", 0, "FIXED", 38, 2, None, True),
)
_SCRATCH_SUFFIX: re.Pattern[str] = re.compile(r"__sqlbabel_[0-9a-f]+_[0-9a-f]+")
_PINNED: SessionParameters = (("DATE_OUTPUT_FORMAT", "YYYY-MM-DD"),)
_FUNCTIONS: tuple[str, ...] = (
    "CREATE FUNCTION order_total(qty NUMBER) RETURNS NUMBER AS $$ qty $$",
)
_FAILURE: StatementResult = StatementResult(
    query_id="fake-error-query",
    columns=(),
    table=None,
    failure=WarehouseFailure(errno=100051, sqlstate="22012"),
)


SETUP_QUERY: str = "SELECT t.c FROM t"
_COMPILE_FAILURE: WarehouseFailure = WarehouseFailure(
    errno=1003, sqlstate="42000", message="syntax error line 1 at position 10 unexpected 'order'"
)


def fake_table(statement: str) -> pa.Table:
    """The rows the fake warehouse returns for a statement."""
    return pa.table(
        {
            "ORDINAL": pa.array([1, 2], type=pa.int8()),
            "VALUE": pa.array([Decimal(len(statement)) / 100, None], type=pa.decimal128(38, 2)),
        }
    )


def _rows(statement: str) -> StatementResult:
    return StatementResult(
        query_id=f"fake-query-{len(statement)}",
        columns=_COLUMNS,
        table=fake_table(statement),
        failure=None,
    )


class FakeSession:
    """Answers from scripted responses; a failing batch returns `None` like a SQL error does."""

    def __init__(
        self,
        *,
        responses: dict[str, StatementResult],
        batch_fails: bool,
        log: list[str],
        parameters: SessionParameters = (),
    ) -> None:
        self._responses: dict[str, StatementResult] = responses
        self._parameters: SessionParameters = parameters
        self.broken: frozenset[str] = frozenset()
        self.uncompilable: frozenset[str] = frozenset()
        self.failing_setup: frozenset[str] = frozenset()
        self.needs_setup: frozenset[str] = frozenset()
        self._set_up: bool = False
        self._batch_fails: bool = batch_fails
        self._log: list[str] = log

    def warehouse_version(self) -> str:
        return "0.0.0-fake"

    def connector(self) -> str:
        return "fake-connector 0"

    def run_batch(self, statements: Sequence[str]) -> list[StatementResult] | None:
        self._log.append("batch")
        for _ in self.broken.intersection(statements):
            raise StatementNotRecordableError("Snowflake error 2139 is not a case outcome")
        answers: dict[bool, list[StatementResult] | None] = {
            False: [self._responses[statement] for statement in statements],
            True: None,
        }
        return answers[self._batch_fails]

    def run_one(
        self, *, statement: str, expected_error: bool = False, unset_variable: str | None = None
    ) -> StatementResult:
        self._log.append("one")
        for _ in self.broken.intersection({statement}):
            raise StatementNotRecordableError("Snowflake error 2139 is not a case outcome")
        return self._responses[_SCRATCH_SUFFIX.sub("", statement)]

    def compile_failure(self, statement: str) -> WarehouseFailure | None:
        failures: dict[bool, WarehouseFailure | None] = {True: _COMPILE_FAILURE, False: None}
        missing: bool = statement in self.needs_setup and not self._set_up
        return failures[statement in self.uncompilable or missing]

    def execute(self, statement: str) -> int | None:
        self._log.append(" ".join(statement.split()[:2]).lower())
        self._set_up = True
        for _ in self.failing_setup.intersection({statement}):
            raise RecorderError("setup statement failed: 002003 (42S02): Table 'T' does not exist")
        return {"INSERT": 1}.get(statement.split()[0])

    def current_schema(self) -> str | None:
        return "ORDERS"

    def session_parameters(self) -> dict[str, str]:
        return {"QUERY_TAG": "fake"} | {name: str(value) for name, value in self._parameters}

    def close(self) -> None:
        self._log.append("close")


def record_effect(directory: Path, *, stale: bool, failed: bool) -> tuple[list[str], list[int]]:
    """An empty table gains one row; the recorded files, not the fake, supply the counts."""
    document: dict[str, object] = json.loads(PENDING_FILE)
    statement = "INSERT INTO orders VALUES (1)"
    probe = "SELECT * FROM orders ORDER BY 1"
    document["setup"] = ["CREATE TABLE orders (id INT)"]
    document["source_sql"] = statement
    parts: dict[str, object] = {
        "setup": document["setup"],
        "state": [{"table": "orders"}],
        "parameters": document["session_parameters"],
        "statements": [statement],
    }
    hashes: dict[str, str] = {
        f"{k}_sha256": hashlib.sha256(
            json.dumps(v, sort_keys=True, separators=(",", ":")).encode()
        ).hexdigest()
        for k, v in parts.items()
    }
    document["effect"] = {"statements": [statement], "probes": [probe], "parts": hashes}
    document["setup"] = {False: document["setup"], True: ["CREATE TABLE orders (other INT)"]}[stale]
    (directory / f"{CASE_HASH}.json").write_text(json.dumps(document))
    log: list[str] = []
    results: Path = directory / "results"

    class OrdersSession(FakeSession):
        def run_one(
            self, *, statement: str, expected_error: bool = False, unset_variable: str | None = None
        ) -> StatementResult:
            log.append(statement)
            inserted: bool = "insert into" in log
            rows: pa.Table = pa.table({"ID": pa.array([1][: int(inserted)], type=pa.int64())})
            result: StatementResult = StatementResult(
                None, (ColumnDescription("ID", 0, "FIXED", 38, 0, None, True),), rows, None
            )
            return {True: _FAILURE, False: result}[inserted and failed]

    record_pending(
        cases=load_pending(directory),
        results=results,
        batch_size=1,
        open_session=lambda params: OrdersSession(
            responses={}, batch_fails=False, log=log, parameters=params
        ),
        clock=lambda: "2026-01-01T00:00:00Z",
    )
    metadata: dict[str, str] = json.loads((results / f"{CASE_HASH}.json").read_text())
    receipt: dict = json.loads((results / f"{CASE_HASH}.effect.json").read_text())
    assert receipt["outcomes"] == [{"outcome": "done", "command": "INSERT", "affected_rows": 1}]
    counts: list[int] = []
    for phase in ("before", "after"):
        data: bytes = (results / f"{CASE_HASH}.p0.{phase}.arrow").read_bytes()
        reading: dict[str, object] = receipt["probes"][0][phase]
        counts.append(pa.ipc.open_file(data).read_all().num_rows)
        log.append(str(hashlib.sha256(data).hexdigest() == reading["arrow_sha256"]))
    return [*log, metadata["outcome"], receipt["outcomes"][0]["outcome"]], counts


def _pending_case(
    *,
    statement: str,
    parameters: SessionParameters,
    values: bool = True,
    with_functions: bool = False,
    compile_error: bool = False,
) -> PendingCase:
    return PendingCase(
        case_hash=hashlib.sha256(statement.encode("utf-8")).hexdigest(),
        case_reference=f"fake.toml#{len(statement)}",
        source_dialect="snowflake",
        session_parameters=parameters,
        source_sql=statement,
        duckdb_version="v2.0.0",
        values=values,
        setup_sql=_FUNCTIONS * with_functions,
        pinned_parameters=_PINNED,
        compile_error=compile_error,
    )


def _recorded_file(*, results: Path, case: PendingCase) -> RecordedFile:
    text: str = (results / f"{case.case_hash}.json").read_text(encoding="utf-8")
    metadata: dict[str, object] = json.loads(text)
    arrow_files: list[bytes] = [
        path.read_bytes() for path in results.glob(f"{case.case_hash}.arrow")
    ]
    claimed: list[object] = [metadata.get("arrow_sha256")]
    return (
        str(metadata.get("outcome", "preexisting")),
        "-query" not in text
        and "query-" not in text
        and len(str(metadata.get("query_id_sha256", ""))) == 64,
        [hashlib.sha256(data).hexdigest() for data in arrow_files] == list(filter(None, claimed)),
        all(
            pa.ipc.open_file(pa.BufferReader(data)).read_all().equals(fake_table(case.source_sql))
            for data in arrow_files
        ),
        json.dumps(metadata.get("row_count")),
    )


def record(
    *,
    directory: Path,
    statements: Sequence[str],
    failing: frozenset[str],
    batch_fails: bool,
    parameters: Sequence[SessionParameters],
    preexisting: Sequence[str],
    without_values: frozenset[str] = frozenset(),
    with_functions: frozenset[str] = frozenset(),
) -> tuple[int, int, list[str], list[RecordedFile]]:
    """Record with a fake session; returns counts, the session log and what each case stored."""
    cases: list[PendingCase] = [
        _pending_case(
            statement=statement,
            parameters=parameters[index % len(parameters)],
            values=statement not in without_values,
            with_functions=statement in with_functions,
        )
        for index, statement in enumerate(statements)
    ]
    results: Path = directory / "results"
    results.mkdir()
    for statement in preexisting:
        stored: PendingCase = _pending_case(statement=statement, parameters=())
        (results / f"{stored.case_hash}.json").write_text("{}", encoding="utf-8")
    responses: dict[str, StatementResult] = {
        **{statement: _rows(statement) for statement in statements},
        **{statement: _FAILURE for statement in failing},
    }
    log: list[str] = []

    def open_session(opened: SessionParameters) -> WarehouseSession:
        log.append("open")
        return FakeSession(responses=responses, batch_fails=batch_fails, log=log, parameters=opened)

    summary: RecordSummary = record_pending(
        cases=cases,
        results=results,
        open_session=open_session,
        batch_size=10,
        clock=lambda: "2026-01-01T00:00:00Z",
    )
    files: list[RecordedFile] = [_recorded_file(results=results, case=case) for case in cases]
    return summary.recorded, summary.failures, log, files


def broken_case_message(*, directory: Path, statements: Sequence[str], broken: str) -> str:
    """The recorder's error when one statement of a batch does not compile on the warehouse."""
    cases: list[PendingCase] = [
        _pending_case(statement=statement, parameters=()) for statement in statements
    ]
    responses: dict[str, StatementResult] = {
        statement: _rows(statement) for statement in statements
    }

    def open_session(_: SessionParameters) -> WarehouseSession:
        session: FakeSession = FakeSession(responses=responses, batch_fails=False, log=[])
        session.broken = frozenset({broken})
        return session

    try:
        record_pending(
            cases=cases,
            results=directory,
            open_session=open_session,
            batch_size=10,
            clock=lambda: "2026-01-01T00:00:00Z",
        )
    except RecorderError as error:
        return str(error)
    return ""


def precheck(
    *,
    directory: Path,
    statements: Sequence[str],
    uncompilable: frozenset[str],
    declared: frozenset[str],
    with_functions: frozenset[str],
) -> tuple[str, list[str], int]:
    """Record cases some of which do not compile; the error, the session log and files written."""
    cases: list[PendingCase] = [
        _pending_case(
            statement=statement,
            parameters=(),
            with_functions=statement in with_functions,
            compile_error=statement in declared,
        )
        for statement in statements
    ]
    responses: dict[str, StatementResult] = {
        statement: _rows(statement) for statement in statements
    }
    log: list[str] = []

    def open_session(_: SessionParameters) -> WarehouseSession:
        log.append("open")
        session: FakeSession = FakeSession(responses=responses, batch_fails=False, log=log)
        session.uncompilable = uncompilable
        return session

    results: Path = directory / "results"
    message: str = ""
    try:
        record_pending(
            cases=cases,
            results=results,
            open_session=open_session,
            batch_size=10,
            clock=lambda: "2026-01-01T00:00:00Z",
        )
    except RecorderError as error:
        message = str(error)
    return message, log, len(list(results.glob("*.json")))


def record_setup(
    *,
    directory: Path,
    setup: Sequence[str],
    failing_setup: frozenset[str],
    uncompilable: frozenset[str],
) -> tuple[list[str], tuple[str, ...], bool, bool]:
    """Record a plain and a setup case; the log, the refusals and whether each was stored."""
    plain: PendingCase = _pending_case(statement="SELECT 1", parameters=())
    query: str = SETUP_QUERY
    with_setup: PendingCase = replace(
        _pending_case(statement=query, parameters=()), setup=tuple(setup)
    )
    log: list[str] = []

    def open_session(_: SessionParameters) -> WarehouseSession:
        log.append("open")
        session: FakeSession = FakeSession(
            responses={"SELECT 1": _rows("SELECT 1"), query: _rows(query)},
            batch_fails=False,
            log=log,
        )
        session.failing_setup = failing_setup
        session.needs_setup = frozenset({query})
        session.uncompilable = uncompilable
        return session

    results: Path = directory / "results"
    summary: RecordSummary = record_pending(
        cases=[with_setup, plain],
        results=results,
        open_session=open_session,
        batch_size=10,
        clock=lambda: "2026-01-01T00:00:00Z",
    )
    stored: list[bool] = [
        (results / f"{case.case_hash}.json").exists() for case in (plain, with_setup)
    ]
    return log, tuple(reason for _, reason in summary.refused), stored[0], stored[1]


def recorded_parameters(
    *, directory: Path, parameters: SessionParameters
) -> tuple[dict[str, object], bool]:
    """Record one case; its stored effective parameters, and whether the snapshot hash is set."""
    statement: str = "SELECT 1"
    case: PendingCase = _pending_case(statement=statement, parameters=parameters)
    results: Path = directory / "results"
    results.mkdir()

    def open_session(opened: SessionParameters) -> WarehouseSession:
        return FakeSession(
            responses={statement: _rows(statement)}, batch_fails=False, log=[], parameters=opened
        )

    record_pending(
        cases=[case],
        results=results,
        open_session=open_session,
        batch_size=10,
        clock=lambda: "2026-01-01T00:00:00Z",
    )
    metadata: dict[str, object] = json.loads(
        (results / f"{case.case_hash}.json").read_text(encoding="utf-8")
    )
    return (
        cast(dict[str, object], metadata["effective_parameters"]),
        len(str(metadata["parameters_sha256"])) == 64,
    )


def session_defaults(*, directory: Path, names: frozenset[str]) -> dict[str, object]:
    """The defaults file written for `names` from a fake session reporting TIMEZONE."""
    out: Path = directory / "session_defaults.json"

    def open_session(opened: SessionParameters) -> WarehouseSession:
        return FakeSession(
            responses={}, batch_fails=False, log=[], parameters=(("TIMEZONE", "UTC"),)
        )

    record_session_defaults(
        out=out, names=names, open_session=open_session, clock=lambda: "2026-01-01T00:00:00Z"
    )
    return json.loads(out.read_text(encoding="utf-8"))

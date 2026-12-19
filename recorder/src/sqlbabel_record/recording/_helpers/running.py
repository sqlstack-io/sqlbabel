"""Running one batch of cases."""

from __future__ import annotations

import secrets
from collections.abc import Sequence
from dataclasses import replace

from sqlbabel_record.recording._helpers.functions import scratch_functions
from sqlbabel_record.recording._helpers.precheck import compile_failure
from sqlbabel_record.recording.constants import (
    COUNTED_DML,
    CREATE_TABLE,
    MERGE,
    PLACEHOLDER_OPENING,
    SCRATCH_NONCE_BYTES,
    TABLE_COPIES,
)
from sqlbabel_record.recording.exceptions import RecorderError, StatementNotRecordableError
from sqlbabel_record.recording.models import PendingCase, ScratchFunctions, StatementResult
from sqlbabel_record.recording.types import WarehouseSession


def run_cases(*, session: WarehouseSession, batch: Sequence[PendingCase]) -> list[StatementResult]:
    """One result per case, in order; cases creating functions run alone in a scratch schema."""
    plain: list[PendingCase] = [case for case in batch if not case.setup_sql]
    answered: dict[str, StatementResult] = dict(
        zip(
            (case.case_hash for case in plain),
            _run_plain(session=session, batch=plain),
            strict=True,
        )
    )
    return [
        answered[case.case_hash]
        if not case.setup_sql
        else _run_with_functions(session=session, case=case)
        for case in batch
    ]


def _run_plain(*, session: WarehouseSession, batch: Sequence[PendingCase]) -> list[StatementResult]:
    """One request for the batch, or one per case so a statement error names its case."""
    statements: list[str] = [case.source_sql for case in batch]
    try:
        batched: list[StatementResult] | None = (
            session.run_batch(statements) if len(statements) > 1 else None
        )
    except StatementNotRecordableError:
        batched = None
    if batched is None:
        return [_run_one(session=session, case=case) for case in batch]
    if len(batched) != len(statements):
        raise RecorderError(
            f"the warehouse returned {len(batched)} results for {len(statements)} statements"
        )
    return batched


def _run_with_functions(*, session: WarehouseSession, case: PendingCase) -> StatementResult:
    """The case's functions created under unique names in the session's schema, then dropped."""
    if session.current_schema() is None:
        raise RecorderError(
            f"case {case.case_reference} creates functions: "
            "set SNOWFLAKE_SCHEMA to a scratch schema"
        )
    scratch: ScratchFunctions = scratch_functions(
        setup_sql=case.setup_sql,
        source_sql=case.source_sql,
        case_hash=case.case_hash,
        run_nonce=secrets.token_hex(SCRATCH_NONCE_BYTES),
    )
    try:
        for statement in scratch.setup_sql:
            try:
                session.execute(statement)
            except RecorderError as error:
                raise RecorderError(
                    f"case {case.case_reference} (pending file {case.case_hash}.json): {error}"
                ) from error
        return _run_one(session=session, case=replace(case, source_sql=scratch.source_sql))
    finally:
        for statement in scratch.drop_sql:
            session.execute(statement)


def run_with_setup(*, session: WarehouseSession, case: PendingCase) -> StatementResult:
    """The case's setup statements in order, then its query once; a refusal when either fails."""
    reference: str = f"case {case.case_reference} (pending file {case.case_hash}.json)"
    if any(PLACEHOLDER_OPENING in text for text in (*case.setup, case.source_sql)):
        return _refused(
            f"{reference} names a run placeholder that was never substituted, so nothing ran"
        )
    for number, statement in enumerate(case.setup, start=1):
        try:
            session.execute(statement)
        except RecorderError as error:
            return _refused(
                f"{reference}: setup statement {number} failed, so its query was not run: {error}"
            )
    if case.effect is not None:
        probes: tuple[str, ...] = case.effect.probes
        before: list[StatementResult] = _read_probes(session=session, probes=probes)
        outcomes: tuple[dict[str, str | int], ...] = tuple(
            _mutation(session=session, statement=statement) for statement in case.effect.statements
        )
        after: list[StatementResult] = _read_probes(session=session, probes=probes)
        return StatementResult(
            None, (), None, None, probes=tuple(zip(before, after, strict=True)), outcomes=outcomes
        )
    failure: str | None = compile_failure(session=session, case=case)
    if failure is not None:
        return _refused(
            f"does not compile on Snowflake after its setup, so it was not run: {failure}; "
            "declare `compile_error = true` on a case recording the refusal"
        )
    return _run_one(session=session, case=case)


def _mutation(*, session: WarehouseSession, statement: str) -> dict[str, str | int]:
    count: int | None = session.execute(statement)
    words: list[str] = statement.upper().split()
    if words[0] in COUNTED_DML:
        if count is None or count < 0:
            raise RecorderError("missing affected row count")
        command: str = "MERGE INTO" if words[0] == MERGE else words[0]
        return {"outcome": "done", "command": command, "affected_rows": count}
    command = " ".join(words[:2])
    if command == CREATE_TABLE and words[3] in TABLE_COPIES:
        command += " " + words[3]
    return {"outcome": "done", "command": command}


def _read_probes(*, session: WarehouseSession, probes: tuple[str, ...]) -> list[StatementResult]:
    readings: list[StatementResult] = []
    for probe in probes:
        reading: StatementResult = session.run_one(statement=probe)
        if reading.table is None or reading.failure is not None or reading.refusal is not None:
            raise RecorderError("effect probe did not return recordable rows")
        readings.append(reading)
    return readings


def _refused(reason: str) -> StatementResult:
    return StatementResult(query_id=None, columns=(), table=None, failure=None, refusal=reason)


def _run_one(*, session: WarehouseSession, case: PendingCase) -> StatementResult:
    try:
        if case.compile_error and case.setup:
            match case.setup[-1].upper().split():
                case ["UNSET", variable]:
                    return session.run_one(statement=case.source_sql, unset_variable=variable)
        return session.run_one(statement=case.source_sql, expected_error=case.expected_error)
    except RecorderError as error:
        raise RecorderError(
            f"case {case.case_reference} (pending file {case.case_hash}.json) failed: {error}"
        ) from error

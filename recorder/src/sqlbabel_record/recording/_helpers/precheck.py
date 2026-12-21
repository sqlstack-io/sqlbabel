"""Compiling every pending case before anything is recorded."""

from __future__ import annotations

from collections.abc import Mapping, Sequence

from sqlbabel_record.recording.constants import (
    ASSIGNED_READ,
    COMPILE_FAILURE_SQLSTATE_CLASSES,
    IMMEDIATE,
    IMMEDIATE_READ,
    STAGED_READ,
)
from sqlbabel_record.recording.models import PendingCase, WarehouseFailure
from sqlbabel_record.recording.types import SessionParameters, WarehouseSession


def compile_failures(
    *,
    groups: Mapping[SessionParameters, Sequence[PendingCase]],
    sessions: Mapping[SessionParameters, WarehouseSession],
) -> list[str]:
    """Each case Snowflake will not compile, but those declaring it or creating functions."""
    failures: list[str] = []
    for parameters, group in groups.items():
        for case in group:
            if case.setup_sql:
                continue
            failure: str | None = compile_failure(session=sessions[parameters], case=case)
            if failure is not None:
                failures.append(failure)
    return failures


def compile_failure(*, session: WarehouseSession, case: PendingCase) -> str | None:
    """Why Snowflake will not compile the case's query, unless the case declares it does not."""
    statement: str = case.source_sql
    if statement.upper().startswith(IMMEDIATE):
        query: str | None = _immediate_read(case)
        if query is None:
            return f"{case.case_reference}: expected a literal integer query"
        statement = query
    elif case.compile_error:
        return None
    failure: WarehouseFailure | None = session.compile_failure(statement)
    sqlstate: str = "" if failure is None else str(failure.sqlstate or "")
    if failure is None or sqlstate[:2] not in COMPILE_FAILURE_SQLSTATE_CLASSES:
        return None
    return (
        f"{case.case_reference} (pending file {case.case_hash}.json): Snowflake "
        f"error {failure.errno} (SQLSTATE {sqlstate}): {failure.message or ''}"
    )


def _immediate_read(case: PendingCase) -> str | None:
    """EXPLAIN accepts the inner SELECT, never its EXECUTE IMMEDIATE wrapper."""
    if not case.setup and (read := IMMEDIATE_READ.fullmatch(case.source_sql)):
        return read[1] or read[2]
    if len(case.setup) == 1 and (assignment := ASSIGNED_READ.fullmatch(case.setup[0])):
        if case.source_sql.upper() == IMMEDIATE + "$" + assignment[1].upper():
            return assignment[2]
    match case.setup:
        case [create, unload] if (
            (copy := STAGED_READ.fullmatch(unload))
            and create == f"CREATE STAGE {copy[1]}"
            and case.source_sql == f"EXECUTE IMMEDIATE FROM @{copy[1]}/{copy[2]}"
        ):
            return copy[3]
    return None

"""Compiling every pending case before anything is recorded."""

from __future__ import annotations

from collections.abc import Mapping, Sequence

from sqlbabel_record.recording.constants import COMPILE_FAILURE_SQLSTATE_CLASSES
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
    if case.compile_error:
        return None
    failure: WarehouseFailure | None = session.compile_failure(case.source_sql)
    sqlstate: str = "" if failure is None else str(failure.sqlstate or "")
    if failure is None or sqlstate[:2] not in COMPILE_FAILURE_SQLSTATE_CLASSES:
        return None
    return (
        f"{case.case_reference} (pending file {case.case_hash}.json): Snowflake "
        f"error {failure.errno} (SQLSTATE {sqlstate}): {failure.message or ''}"
    )

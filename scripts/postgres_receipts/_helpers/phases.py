"""The phase a case's parse-only answer and execution answer establish, and its wording."""

from __future__ import annotations

from scripts.postgres_receipts.constants import (
    ACCEPTED,
    BASIS_AFTER_PARSE,
    BASIS_CLASS,
    BASIS_PARSE_ONLY,
    BASIS_RAN,
    BASIS_SQLSTATE,
    CLASS_WIDTH,
    RUNTIME_ERROR,
    SEMANTIC_CLASSES,
    SEMANTIC_ERROR,
    SYNTAX_ERROR,
    SYNTAX_SQLSTATES,
    UNSUPPORTED_FEATURE,
    UNSUPPORTED_SQLSTATES,
)
from scripts.postgres_receipts.models import Failure, Observation


def refused(refusal: Failure | None) -> bool:
    """Whether the parse-only check refused the text as a syntax error, so execution is moot."""
    return refusal is not None and refusal.sqlstate in SYNTAX_SQLSTATES


def execution_phase(sqlstate: str) -> tuple[str, str]:
    """The phase and basis of an error that execution raised after the text parsed."""
    sqlclass: str = sqlstate[:CLASS_WIDTH]
    if sqlstate in SYNTAX_SQLSTATES:
        return SEMANTIC_ERROR, BASIS_AFTER_PARSE.format(sqlstate=sqlstate)
    if sqlclass in SEMANTIC_CLASSES:
        return SEMANTIC_ERROR, BASIS_CLASS.format(sqlclass=sqlclass)
    if sqlstate in UNSUPPORTED_SQLSTATES:
        return UNSUPPORTED_FEATURE, BASIS_SQLSTATE.format(sqlstate=sqlstate)
    return RUNTIME_ERROR, BASIS_SQLSTATE.format(sqlstate=sqlstate)


def decide(*, check: str, refusal: Failure | None, failure: Failure | None) -> Observation:
    """The case's observation: a syntax refusal decides alone, else execution's error or success."""
    parse_only: str | None = None if refusal is None else refusal.sqlstate
    if refusal is not None and refused(refusal):
        return Observation(
            phase=SYNTAX_ERROR,
            basis=BASIS_PARSE_ONLY.format(sqlstate=refusal.sqlstate),
            engine_code=refusal.sqlstate,
            parse_only_code=parse_only,
            message=refusal.message,
            parser_check=check,
        )
    if failure is None:
        return Observation(
            phase=ACCEPTED,
            basis=BASIS_RAN,
            engine_code=None,
            parse_only_code=parse_only,
            message=None,
            parser_check=check,
        )
    phase, basis = execution_phase(failure.sqlstate)
    return Observation(
        phase=phase,
        basis=basis,
        engine_code=failure.sqlstate,
        parse_only_code=parse_only,
        message=failure.message,
        parser_check=check,
    )

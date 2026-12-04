"""The phase a case's parse-only answer and execution answer establish, and its wording."""

from __future__ import annotations

from scripts.postgres_receipts.constants import (
    ACCEPTED,
    BASIS_AFTER_PARSE,
    BASIS_CLASS,
    BASIS_PARSE_ONLY,
    BASIS_RAN,
    BASIS_RAW_PARSER,
    BASIS_SQLSTATE,
    CLASS_WIDTH,
    RAW_PARSER_REFUSAL,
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


def decide(
    *, check: str, refusal: Failure | None, failure: Failure | None, raw_parser: str | None = None
) -> Observation:
    """Syntax refusal first, then a parse-only refusal `raw_parser` refused too, else execution."""
    parse_only: str | None = None if refusal is None else refusal.sqlstate
    if refusal is not None and (refused(refusal) or raw_parser is not None):
        syntax: bool = refused(refusal)
        return Observation(
            phase=SYNTAX_ERROR if syntax else RAW_PARSER_REFUSAL,
            basis=(BASIS_PARSE_ONLY if syntax else BASIS_RAW_PARSER).format(
                sqlstate=refusal.sqlstate
            ),
            engine_code=refusal.sqlstate,
            parse_only_code=parse_only,
            message=refusal.message,
            parser_check=check,
            raw_parser=None if syntax else raw_parser,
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

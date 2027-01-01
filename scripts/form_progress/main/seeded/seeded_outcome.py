"""What the SQL for a random number from a seed is worth on one warehouse."""

from __future__ import annotations

from typing import Any

from scripts.form_progress.constants import (
    KEPT_AS_WRITTEN,
    NOT_READ,
    NOT_TESTED,
    REFUSED,
    SEEDED_CALLS,
    SEEDED_FUNCTION,
    WRONG,
)
from scripts.form_progress.main.seeded.is_seeded_number import is_seeded_number
from scripts.form_progress.models import AnswerFile, Requirement, SavedAnswers, Shown, Step


def seeded_outcome(
    *,
    requirement: Requirement,
    step: Step,
    shown: Shown,
    target: str,
    answers: dict[str, AnswerFile],
) -> str:
    """The same call on its own warehouse, which real answers show it takes, or a refusal."""
    if shown.tree is None:
        return NOT_READ
    written: dict[str, Any] = shown.written.get(target, {})
    sql: object = written.get("sql")
    if target != requirement.warehouse:
        return REFUSED if sql is None else WRONG
    function: str = step.settings[SEEDED_FUNCTION]
    (seed,) = step.operands
    call: str = f"{SEEDED_CALLS[function]}({f'({seed})' if str(seed).startswith('-') else seed})"
    if sql != call or written.get("differences"):
        return WRONG
    for asked in (requirement.sql, call):
        saved: SavedAnswers | None = answers[target].saved.get((asked, ()))
        if saved is None or () not in saved.answers:
            return NOT_TESTED
        if not is_seeded_number(function=function, answer=saved.answers[()]):
            return WRONG
    return KEPT_AS_WRITTEN

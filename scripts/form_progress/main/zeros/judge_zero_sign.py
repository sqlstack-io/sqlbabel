"""Two answers of which one has the other sign of a zero, or an infinity made from it."""

from __future__ import annotations

from scripts.form_progress._helpers.floats import float_answer, is_answer
from scripts.form_progress.constants import BIGQUERY, KNOWN_DIFFERENCE, WRONG
from scripts.form_progress.main.roundings.rounded_by import rounded_by
from scripts.form_progress.main.zeros.is_flipped_zero import is_flipped_zero
from scripts.form_progress.main.zeros.zero_sign_names import zero_sign_names
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Answer, Row


def judge_zero_sign(
    *,
    requirement: Requirement,
    row: Row,
    pair: tuple[Answer, Answer],
    target: str,
    differences: list[str],
) -> str | None:
    """Only BigQuery may have it, beside the right answer. `None` where neither has."""
    names: frozenset[str] = zero_sign_names(requirement=requirement, target=target)
    there: Requirement = (
        rounded_by(requirement=requirement, warehouse=target, differences=differences)
        or requirement
    )
    asked: tuple[Requirement, Requirement] = (requirement, there)
    sides: list[tuple[Requirement, Answer]] = list(zip(asked, pair, strict=True))
    if requirement.warehouse != BIGQUERY:
        sides.reverse()
    (on_bigquery, its_answer), (elsewhere, other_answer) = sides
    if is_flipped_zero(requirement=elsewhere, row=row, answer=other_answer, names=names):
        return WRONG
    if not is_flipped_zero(requirement=on_bigquery, row=row, answer=its_answer, names=names):
        return None
    right: float | None = float_answer(requirement=elsewhere, row=row).number
    is_right: bool = is_answer(requirement=elsewhere, answer=other_answer, number=right)
    return KNOWN_DIFFERENCE if is_right else WRONG

"""The answers of two warehouses, with the signs that BigQuery's zeros should have had."""

from __future__ import annotations

from scripts.form_progress.constants import BIGQUERY
from scripts.form_progress.main.roundings.rounded_by import rounded_by
from scripts.form_progress.main.zeros.with_right_zero import with_right_zero
from scripts.form_progress.main.zeros.zero_sign_names import zero_sign_names
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Answer, Row


def with_right_zeros(
    *,
    requirement: Requirement,
    pairs: dict[Row, tuple[Answer, Answer]],
    target: str,
    differences: list[str],
) -> dict[Row, tuple[Answer, Answer]]:
    """Only BigQuery's answers change, so every pair is then judged as any other is."""
    names: frozenset[str] = zero_sign_names(requirement=requirement, target=target)
    if not names:
        return pairs
    rows: tuple[Row, ...] = tuple(pairs)
    if requirement.warehouse == BIGQUERY:
        return {
            row: (
                with_right_zero(
                    requirement=requirement, row=row, answer=own, names=names, rows=rows
                ),
                theirs,
            )
            for row, (own, theirs) in pairs.items()
        }
    there: Requirement = (
        rounded_by(requirement=requirement, warehouse=target, differences=differences)
        or requirement
    )
    return {
        row: (
            own,
            with_right_zero(requirement=there, row=row, answer=theirs, names=names, rows=rows),
        )
        for row, (own, theirs) in pairs.items()
    }

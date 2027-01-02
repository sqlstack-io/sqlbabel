"""The square root of a decimal beside another warehouse's."""

from __future__ import annotations

from scripts.form_progress._helpers.steps import decimal_of
from scripts.form_progress.constants import (
    DECIMAL_ROOT,
    KEEPS,
    MOST_SURE_WHOLE,
    NINE_DECIMALS,
    POSTGRES,
    ROOT_DIGITS,
)
from scripts.form_progress.main.roots.decimal_root import is_decimal_root
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Answer, Row
from scripts.form_requirements.models import DecimalType


def judge_decimal_root(
    *,
    requirement: Requirement,
    row: Row,
    pair: tuple[Answer, Answer],
    differences: list[str],
    target: str,
) -> bool | None:
    """Each answer must be its own warehouse's, even where both are equal. `None` for others."""
    asked: object = requirement.asks
    if not isinstance(asked, Step) or asked.operation != DECIMAL_ROOT:
        return False if ROOT_DIGITS in differences else None
    (operand,) = asked.operands
    kind: DecimalType = decimal_of(operand=operand, requirement=requirement)
    is_sure: bool = kind.precision - kind.scale <= MOST_SURE_WHOLE
    is_exact: bool = target == POSTGRES and asked.settings[KEEPS] == NINE_DECIMALS and is_sure
    return differences == ([] if is_exact else [ROOT_DIGITS]) and all(
        is_decimal_root(
            requirement=requirement, step=asked, row=row, answer=answer, warehouse=warehouse
        )
        for answer, warehouse in zip(pair, (requirement.warehouse, target), strict=True)
    )

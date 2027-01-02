"""PostgreSQL's whole power of a decimal beside another warehouse's."""

from __future__ import annotations

from scripts.form_progress._helpers.steps import decimal_of
from scripts.form_progress.constants import (
    DECIMAL_POWER,
    DROPPED_POWER_DIGITS,
    EXPONENT,
    SURE_POWER_DIGITS,
)
from scripts.form_progress.main.powers.is_decimal_power import is_decimal_power
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Answer, Row
from scripts.form_requirements.models import DecimalType


def judge_decimal_power(
    *,
    requirement: Requirement,
    row: Row,
    pair: tuple[Answer, Answer],
    differences: list[str],
    target: str,
) -> bool | None:
    """Each answer must be its own warehouse's, even where both are equal. `None` for others."""
    asked: object = requirement.asks
    if not isinstance(asked, Step) or asked.operation != DECIMAL_POWER:
        return False if DROPPED_POWER_DIGITS in differences else None
    (operand,) = asked.operands
    kind: DecimalType = decimal_of(operand=operand, requirement=requirement)
    keeps_all: bool = not kind.scale or (
        asked.settings[EXPONENT] * kind.precision <= SURE_POWER_DIGITS
    )
    return differences == ([] if keeps_all else [DROPPED_POWER_DIGITS]) and all(
        is_decimal_power(
            requirement=requirement, step=asked, row=row, answer=answer, warehouse=warehouse
        )
        for answer, warehouse in zip(pair, (requirement.warehouse, target), strict=True)
    )

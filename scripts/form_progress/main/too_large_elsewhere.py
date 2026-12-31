"""Whether an answer has more digits than another warehouse can hold."""

from __future__ import annotations

from decimal import Decimal
from fractions import Fraction

from scripts.form_progress._helpers.meaning import values_of, worked_out
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import (
    ABSOLUTE,
    BIGNUMERIC_LIMIT,
    BIGQUERY,
    DATABRICKS,
    DIGITS,
    DIGITS_HELD,
    DIVIDE,
    MULTIPLY,
    NEGATE,
    OUT_OF_RANGE,
    ROUND,
    SNOWFLAKE,
    WHOLE_DIVIDE,
)
from scripts.form_progress.models import Requirement, Step, Worked
from scripts.form_progress.types import Answer, Operand, Row, Values
from scripts.form_requirements.models import DecimalType
from scripts.form_requirements.types import NumberType


def is_too_large_elsewhere(
    *, requirement: Requirement, row: Row, pair: tuple[Answer, Answer], target: str
) -> bool:
    """The source gives the right number, and one of its own answers does not fit `target`."""
    own, theirs = pair
    if theirs != {"error": OUT_OF_RANGE} or not isinstance(own, str):
        return False
    values: Values = values_of(requirement=requirement, row=row)
    right: Worked = worked_out(operand=requirement.asks, values=values, requirement=requirement)
    if right.number != Fraction(own):
        return False
    for step in steps_of(requirement.asks):
        number: Fraction | None = worked_out(
            operand=step, values=values, requirement=requirement
        ).number
        decimals: int | None = _decimals(operand=step, requirement=requirement)
        if number is not None and decimals is not None:
            limit: Fraction | None = (
                _quotient_limit(target=target, step=step, requirement=requirement)
                if step.operation == WHOLE_DIVIDE
                else _limit(target=target, decimals=decimals)
            )
            if limit is not None and abs(number) >= limit:
                return True
    return False


def _limit(*, target: str, decimals: int) -> Fraction | None:
    """The smallest number `target` cannot hold with that many decimals."""
    if target in DIGITS_HELD:
        return Fraction(10) ** (DIGITS_HELD[target] - decimals)
    return BIGNUMERIC_LIMIT if target == BIGQUERY else None


def _quotient_limit(*, target: str, step: Step, requirement: Requirement) -> Fraction | None:
    """Databricks answers in a BIGINT. Snowflake keeps 6 decimals or more beside the answer."""
    if target == DATABRICKS:
        return Fraction(2**63)
    if target != SNOWFLAKE:
        return _limit(target=target, decimals=0)
    scale: int = max(_decimals(operand=one, requirement=requirement) or 0 for one in step.operands)
    return _limit(target=target, decimals=max(scale, min(scale + 6, 12)))


def _decimals(*, operand: Operand, requirement: Requirement) -> int | None:
    """The most decimals an answer can really have. `None` when the values decide."""
    if not isinstance(operand, Step):
        if operand in requirement.columns:
            kind: NumberType = requirement.columns[operand]
            return kind.scale if isinstance(kind, DecimalType) else 0
        return max(0, -int(Decimal(operand).as_tuple().exponent))
    found: list[int] = []
    for one in operand.operands:
        decimals: int | None = _decimals(operand=one, requirement=requirement)
        if decimals is None:
            return None
        found.append(decimals)
    if operand.operation in (NEGATE, ABSOLUTE):
        return found[0]
    if not isinstance(operand.result, DecimalType):
        return None if operand.result is None else 0
    if operand.operation == DIVIDE:
        return operand.result.scale
    if operand.operation == WHOLE_DIVIDE:
        return 0
    if operand.operation == ROUND:
        return max(0, min(operand.settings[DIGITS], operand.result.scale, found[0]))
    exact: int = sum(found) if operand.operation == MULTIPLY else max(found)
    return min(operand.result.scale, exact)

"""Whether an answer has more digits than another warehouse can hold."""

from __future__ import annotations

from decimal import Decimal
from fractions import Fraction

from scripts.form_progress._helpers.meaning import values_of, worked_out
from scripts.form_progress._helpers.steps import decimal_kept, steps_of
from scripts.form_progress.constants import (
    ABSOLUTE,
    BIGINT_LIMIT,
    BIGNUMERIC_DIGITS,
    BIGNUMERIC_LIMIT,
    BIGQUERY,
    CLICKHOUSE,
    DATABRICKS,
    DIGITS,
    DIVIDE,
    EXTREMES,
    INT64_BITS,
    MULTIPLY,
    NEGATE,
    OUT_OF_RANGE,
    ROUND,
    SNOWFLAKE,
    UNITS_HELD,
    WHOLE_DIVIDE,
)
from scripts.form_progress.models import Requirement, Step, Worked
from scripts.form_progress.types import Answer, Operand, Row, Values
from scripts.form_requirements.models import DecimalType, WholeType
from scripts.form_requirements.types import NumberType


def is_too_large_elsewhere(
    *,
    requirement: Requirement,
    row: Row,
    pair: tuple[Answer, Answer],
    target: str,
    units_held: dict[str, int] = UNITS_HELD,
) -> bool:
    """The first of `pair` is right, and it or a right answer on the way does not fit `target`."""
    own, theirs = pair
    if theirs != {"error": OUT_OF_RANGE} or not isinstance(own, str):
        return False
    values: Values = values_of(requirement=requirement, row=row)
    right: Worked = worked_out(operand=requirement.asks, values=values, requirement=requirement)
    if right.number != Fraction(own):
        return False
    for step in steps_of(requirement.asks):
        limit: Fraction | None = _limit(
            target=target, step=step, requirement=requirement, units_held=units_held
        )
        if limit is None:
            continue
        for one in step.operands if step.operation in EXTREMES else (step,):
            number: Fraction | None = worked_out(
                operand=one, values=values, requirement=requirement
            ).number
            if number is None:
                continue
            if abs(number) > limit or number == limit:
                return True
            if (
                number == -limit
                and target != CLICKHOUSE
                and limit not in (BIGINT_LIMIT, BIGNUMERIC_LIMIT)
            ):
                return True
    return False


def _limit(
    *, target: str, step: Step, requirement: Requirement, units_held: dict[str, int]
) -> Fraction | None:
    """The smallest number above zero `target` cannot hold with the decimals of this step."""
    decimals: int | None = _decimals(operand=step, requirement=requirement)
    if decimals is None:
        return None
    if step.operation == WHOLE_DIVIDE and target == DATABRICKS:
        return BIGINT_LIMIT
    if step.operation == WHOLE_DIVIDE and target == SNOWFLAKE:
        sides: list[int | None] = [
            _decimals(operand=one, requirement=requirement) for one in step.operands
        ]
        scale: int = max(one or 0 for one in sides)
        decimals = max(scale, min(scale + 6, 12))
    if target == BIGQUERY and isinstance(step.result, WholeType) and step.result.bits <= INT64_BITS:
        return BIGINT_LIMIT
    kind: DecimalType | None = decimal_kept(step)
    if target == CLICKHOUSE and decimals and kind and kind.precision == BIGNUMERIC_DIGITS:
        return Fraction(2**255, 10**kind.scale)
    if target in units_held:
        return Fraction(units_held[target], 10**decimals)
    return BIGNUMERIC_LIMIT if target == BIGQUERY else None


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

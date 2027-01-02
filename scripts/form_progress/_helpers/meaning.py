"""What a requirement's expression gives, worked out without any warehouse."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_progress._helpers.steps import (
    column_of,
    decimal_of,
    kind_of,
    negated,
    signed_128,
    steps_of,
)
from scripts.form_progress.constants import (
    ABSOLUTE,
    ABSOLUTE_WHOLE,
    ADD,
    AS_DECIMAL,
    BASE,
    BIGNUMERIC,
    BIGNUMERIC_LIMIT,
    BUCKET,
    CAST_DECIMAL,
    CAST_FLOAT,
    CAST_WHOLE,
    CHECKED_NULL,
    COMMON,
    COMMON_DIVISOR,
    COUNT_BITS,
    COUNTED,
    DIGITS,
    DIVIDE,
    DIVIDEND_SIGN,
    DIVIDES,
    ERROR,
    ERROR_EVEN_FOR_NULL,
    EXTREMES,
    FAILS,
    FALSE,
    FEWEST_DECIMALS,
    GREATEST,
    HELD_128,
    HELD_128_LIMIT,
    IS_INFINITE,
    IS_NAN,
    LARGEST_GAP,
    MAX_PRECISION,
    MOST_DECIMALS,
    MULTIPLE_BELOW,
    MULTIPLY,
    NAN,
    NEGATE,
    NEGATE_WHOLE,
    NEVER_NEGATIVE,
    NULL_ON_SMALLEST,
    NULL_OR_TOO_LARGE,
    NULL_PAST,
    NULL_STEPS,
    NULLS,
    ON_ZERO,
    OUT_OF_RANGE,
    PAST,
    REMAINDER,
    REPLACE_WHOLE,
    REPLACED,
    REST_SIGN,
    ROUND,
    ROUND_QUOTIENT,
    ROUND_TO_BIGINT,
    ROUND_WHOLE,
    ROUNDING,
    SIGN,
    SIGNED_128,
    SKIPPED,
    STEPS,
    SUBTRACT,
    SUM_WRAPS,
    TRUTH_AS_NUMBER,
    WHOLE_DIVIDE,
    WHOLE_OPERATIONS,
    WHOLE_POWER,
    WITH,
    WRAPS,
    ZERO,
    ZERO_EVEN_FOR_NULL,
    ZERO_OR_TOO_LARGE,
)
from scripts.form_progress.exceptions import UnsupportedColumnsError
from scripts.form_progress.main.judging.wrapped_round import wrapped_round
from scripts.form_progress.main.roundings.rounded_quotient import rounded_quotient
from scripts.form_progress.models import Requirement, Step, Worked
from scripts.form_progress.types import Answer, Operand, Row, Values
from scripts.form_requirements._helpers.floats import float_of
from scripts.form_requirements._helpers.rounded import sign_of, signed_rounded
from scripts.form_requirements._helpers.wholes import holds, whole_limits, wrapped
from scripts.form_requirements.constants import HALF_AWAY_FROM_ZERO
from scripts.form_requirements.main.floats.text_as_decimal import text_as_decimal
from scripts.form_requirements.main.roundings.rounded_into import rounded_into
from scripts.form_requirements.models import (
    DecimalType,
    FloatType,
    ListType,
    TextType,
    TruthType,
    WholeType,
)
from scripts.form_requirements.types import AnswerType, NumberType


def right_answer(*, requirement: Requirement, row: Row) -> Worked:
    """The answer with every step exact. An engine may work on the zero stored under a NULL."""
    values: Values = values_of(requirement=requirement, row=row)
    found: Worked = worked_out(operand=requirement.asks, values=values, requirement=requirement)
    zeros: Values = {name: text or "0" for name, text in values.items()}
    stored: Worked = worked_out(operand=requirement.asks, values=zeros, requirement=requirement)
    return Worked(number=found.number, too_large=found.too_large or stored.too_large)


def is_wrapped(*, requirement: Requirement, row: Row, own: Answer) -> bool:
    """Whether `own` is what the warehouse's own steps give, which can wrap round."""
    values: Values = values_of(requirement=requirement, row=row)
    try:
        found: Worked = worked_out(
            operand=requirement.asks, values=values, requirement=requirement, wraps=True
        )
    except OverflowError:
        return own == {"error": OUT_OF_RANGE}
    return isinstance(own, str) and Fraction(own) == found.number


def kept_elsewhere(requirement: Requirement) -> DecimalType | None:
    """What other warehouses keep of a divide whose values decide its decimals: 20 or what fits."""
    step: Operand = requirement.asks
    if (
        not isinstance(step, Step)
        or step.operation != DIVIDE
        or step.result is not None
        or any(inner.operation == DIVIDE for inner in steps_of(step)[1:])
    ):
        return None
    dividend, divisor = (
        kind_of(operand=operand, requirement=requirement) for operand in step.operands
    )
    if not isinstance(dividend, DecimalType) or not isinstance(divisor, DecimalType):
        return None
    for scale in range(MOST_DECIMALS, FEWEST_DECIMALS - 1, -1):
        rounds_up: bool = dividend.scale > divisor.scale + scale
        precision: int = dividend.precision - dividend.scale + divisor.scale + rounds_up + scale
        if precision <= MAX_PRECISION:
            return DecimalType(precision, scale)
    return None


def is_quotient_cut(*, requirement: Requirement, row: Row, own: str, theirs: str) -> bool:
    """Whether `theirs` is the exact answer to the decimals kept, and `own` is as near as stated."""
    kept: DecimalType | None = kept_elsewhere(requirement)
    step: Operand = requirement.asks
    if kept is None or not isinstance(step, Step):
        return False
    values: Values = values_of(requirement=requirement, row=row)
    left, right = (
        worked_out(operand=one, values=values, requirement=requirement).number
        for one in step.operands
    )
    if left is None or not right:
        return False
    exact: Fraction = left / right
    gap: Fraction = abs(Fraction(own) - Fraction(theirs))
    return (
        Fraction(theirs)
        == signed_rounded(value=exact, decimals=kept.scale, rounding=step.settings[ROUNDING])
        and gap <= LARGEST_GAP * abs(exact) + LARGEST_GAP
    )


def values_of(*, requirement: Requirement, row: Row) -> Values:
    """The row's values by column."""
    return dict(zip(requirement.columns, row, strict=True))


def worked_out(
    *,
    operand: Operand,
    values: Values,
    requirement: Requirement,
    wraps: bool = False,
    keeps_large: bool = False,
) -> Worked:
    """One part's answer. With `keeps_large` a safe divide gives a number too large for its type."""
    if not isinstance(operand, Step):
        text: str | None = values.get(operand, operand)
        return Worked(number=None if text is None else Fraction(text), too_large=False)
    if operand.operation == SIGN and isinstance(
        kind := kind_of(operand=operand.operands[0], requirement=requirement), FloatType
    ):
        return _sign_of_float(step=operand, kind=kind, values=values, requirement=requirement)
    if operand.operation in (TRUTH_AS_NUMBER, CAST_FLOAT, ROUND_TO_BIGINT):
        return _of_column(step=operand, values=values, requirement=requirement)
    if operand.operation == ROUND_QUOTIENT:
        return _rounded_quotient(step=operand, values=values, requirement=requirement, twice=wraps)
    sides: list[Worked] = [
        worked_out(
            operand=one,
            values=values,
            requirement=requirement,
            wraps=wraps,
            keeps_large=keeps_large,
        )
        for one in operand.operands
    ]
    fails_inside: bool = any(side.too_large for side in sides)
    too_large: bool = fails_inside
    numbers: list[Fraction] = [side.number for side in sides if side.number is not None]
    if operand.operation in EXTREMES:
        return Worked(
            number=_extreme(step=operand, sides=sides),
            too_large=too_large or any(not _fits(step=operand, number=one) for one in numbers),
        )
    if operand.operation in DIVIDES and _gives_zero(step=operand, sides=sides):
        return Worked(number=Fraction(0), too_large=too_large)
    if operand.operation in (ADD, SUBTRACT):
        too_large = too_large or any(not _fits(step=operand, number=one) for one in numbers)
    if (
        len(numbers) != len(sides)
        or (operand.operation in DIVIDES and not numbers[1])
        or _is_null_on_smallest(step=operand, numbers=numbers, requirement=requirement)
    ):
        return Worked(number=None, too_large=too_large)
    if operand.operation in (NEGATE, ABSOLUTE):
        opposite: Fraction = -numbers[0]
        if wraps and operand.settings[PAST] == WRAPS:
            stored: DecimalType = decimal_of(operand=operand.operands[0], requirement=requirement)
            opposite = negated(number=numbers[0], kind=stored)
        is_kept: bool = operand.operation == ABSOLUTE and numbers[0] >= 0
        return Worked(number=numbers[0] if is_kept else opposite, too_large=too_large)
    if operand.operation == SIGN:
        return Worked(number=Fraction(sign_of(numbers[0])), too_large=too_large)
    if operand.result is None or isinstance(
        operand.result, (FloatType, ListType, TextType, TruthType)
    ):
        return Worked(number=None, too_large=too_large)
    if isinstance(operand.result, WholeType):
        number: int = int(_whole(step=operand, numbers=numbers))
        if wraps and operand.settings.get(REST_SIGN) == SUM_WRAPS and number < 0:
            divisor: int = int(numbers[1])
            total: int = wrapped(kind=operand.result, number=number + divisor)
            return Worked(number=_rest(left=total, right=divisor), too_large=too_large)
        if wraps and operand.settings.get(PAST) == WRAPS:
            number = wrapped(kind=operand.result, number=number)
        fits: bool = holds(kind=operand.result, number=number)
        if operand.settings.get(PAST) == MULTIPLE_BELOW and not fits:
            below: int = number - 10 ** -operand.settings[DIGITS]
            return Worked(number=Fraction(below if wraps else number), too_large=too_large)
        can_keep: bool = operand.operation in (ROUND_WHOLE, *COMMON)
        is_null: bool = (
            operand.settings.get(PAST) == NULL_PAST and not (keeps_large and can_keep)
        ) or (not keeps_large and operand.settings.get(ON_ZERO) == NULL_OR_TOO_LARGE)
        is_zero: bool = operand.settings.get(ON_ZERO) == ZERO_OR_TOO_LARGE
        if (is_null or is_zero) and not fits:
            return Worked(number=Fraction(0) if is_zero else None, too_large=too_large)
        return Worked(number=Fraction(number), too_large=too_large or not fits)
    if wraps and operand.settings.get(STEPS) == SIGNED_128:
        return Worked(
            number=signed_128(
                step=operand,
                numbers=numbers,
                scales=[
                    side.scale
                    for one in operand.operands
                    if isinstance(
                        side := kind_of(operand=one, requirement=requirement), DecimalType
                    )
                ],
            ),
            too_large=too_large,
        )
    limit: int = 10 ** (operand.result.precision - operand.result.scale)
    if operand.operation in (AS_DECIMAL, CAST_DECIMAL):
        is_past: bool = is_unheld(answer=numbers[0], kind=operand.result)
        return Worked(number=numbers[0], too_large=too_large or is_past)
    is_round: bool = operand.operation == ROUND
    answer: Fraction = signed_rounded(
        value=numbers[0] if is_round else _exact(step=operand, numbers=numbers),
        decimals=operand.settings[DIGITS] if is_round else operand.result.scale,
        rounding=operand.settings.get(ROUNDING, HALF_AWAY_FROM_ZERO),
    )
    if wraps and is_round and operand.settings[PAST] not in (ERROR, NULL_PAST):
        inner: DecimalType = decimal_of(operand=operand.operands[0], requirement=requirement)
        answer = wrapped_round(step=operand, number=numbers[0], decimals=inner.scale)
        return Worked(number=answer, too_large=too_large)
    is_past = abs(answer) >= limit
    is_safe: bool = (
        operand.settings.get(ON_ZERO) == NULL_OR_TOO_LARGE
        or operand.settings.get(STEPS) == NULL_STEPS
        or operand.settings.get(PAST) == NULL_PAST
    )
    if not keeps_large and is_safe and is_unheld(answer=answer, kind=operand.result):
        return Worked(number=None, too_large=fails_inside)
    return Worked(number=answer, too_large=too_large or is_past)


def _rounded_quotient(
    *, step: Step, values: Values, requirement: Requirement, twice: bool
) -> Worked:
    """A PostgreSQL divide and the rounding around it: both as it does them, or one exact one."""
    (divide,) = step.operands
    left, right = (
        worked_out(operand=one, values=values, requirement=requirement)
        for one in steps_of(divide)[0].operands
    )
    too_large: bool = left.too_large or right.too_large
    if left.number is None or not right.number:
        return Worked(number=None, too_large=too_large)
    answer: Fraction = rounded_quotient(
        requirement=requirement, step=step, sides=(left.number, right.number), twice=twice
    )
    return Worked(number=answer, too_large=too_large)


def is_unheld(*, answer: Fraction, kind: DecimalType) -> bool:
    """Whether the type cannot hold it. A BIGNUMERIC holds some numbers of one more digit."""
    if (kind.precision, kind.scale) == BIGNUMERIC:
        return not -BIGNUMERIC_LIMIT <= answer < BIGNUMERIC_LIMIT
    return abs(answer) >= 10 ** (kind.precision - kind.scale)


def divides_by_zero(*, operand: Operand, values: Values, requirement: Requirement) -> bool:
    """Whether an exact divide in it fails on zero there. Most give NULL for NULL over zero."""
    for step in steps_of(operand):
        if step.operation not in DIVIDES:
            continue
        dividend, divisor = (
            worked_out(operand=one, values=values, requirement=requirement).number
            for one in step.operands
        )
        setting: str = step.settings[ON_ZERO]
        is_error: bool = setting == ERROR and dividend is not None
        if divisor == 0 and (is_error or setting == ERROR_EVEN_FOR_NULL):
            return True
    return False


def _extreme(*, step: Step, sides: list[Worked]) -> Fraction | None:
    """The greatest or the least of the sides that are not NULL, or NULL beside one that is."""
    numbers: list[Fraction] = [side.number for side in sides if side.number is not None]
    if not numbers or (step.settings[NULLS] != SKIPPED and len(numbers) < len(sides)):
        return None
    return max(numbers) if step.operation == GREATEST else min(numbers)


def _fits(*, step: Step, number: Fraction) -> bool:
    """Whether the type of `step`'s answer holds this number. Every side is turned into it."""
    if isinstance(step.result, WholeType):
        return holds(kind=step.result, number=int(number))
    return not isinstance(step.result, DecimalType) or abs(number) < 10 ** (
        step.result.precision - step.result.scale
    )


def _gives_zero(*, step: Step, sides: list[Worked]) -> bool:
    """Whether a divide that answers 0 on zero does so here. A NULL dividend always gives NULL."""
    dividend, divisor = (side.number for side in sides)
    if dividend is None:
        return False
    if divisor is None:
        return step.settings[ON_ZERO] == ZERO_EVEN_FOR_NULL
    return not divisor and step.settings[ON_ZERO] in (
        ZERO,
        ZERO_EVEN_FOR_NULL,
        ZERO_OR_TOO_LARGE,
    )


def _is_null_on_smallest(*, step: Step, numbers: list[Fraction], requirement: Requirement) -> bool:
    """Whether a remainder is NULL there: the smallest number of the dividend's type over -1."""
    if step.settings.get(FAILS) != NULL_ON_SMALLEST:
        return False
    kind: AnswerType | None = kind_of(operand=step.operands[0], requirement=requirement)
    dividend, divisor = numbers
    return isinstance(kind, WholeType) and divisor == -1 and dividend == whole_limits(kind)[0]


def _sign_of_float(
    *, step: Step, kind: FloatType, values: Values, requirement: Requirement
) -> Worked:
    """An exact -1, 0 or 1 for a floating-point column. A calculation there is not worked out."""
    (operand,) = step.operands
    if not isinstance(operand, str):
        raise UnsupportedColumnsError(requirement.sql)
    text: str | None = values.get(operand, operand)
    if text is None:
        return Worked(number=None, too_large=False)
    number: float = float_of(text=text, kind=kind)
    if math.isnan(number):
        return Worked(number=Fraction(step.settings[NAN]), too_large=False)
    return Worked(number=Fraction(sign_of(number)), too_large=False)


def _of_column(*, step: Step, values: Values, requirement: Requirement) -> Worked:
    """A step that turns a floating-point column into another kind of answer."""
    if step.operation == TRUTH_AS_NUMBER:
        return _checked_column(step=step, values=values, requirement=requirement)
    if step.operation == CAST_FLOAT:
        return _decimal_of_column(step=step, values=values, requirement=requirement)
    return _rounded_column(step=step, values=values, requirement=requirement)


def _rounded_column(*, step: Step, values: Values, requirement: Requirement) -> Worked:
    """A floating-point column rounded into a whole-number type. Nothing inside is worked out."""
    name: str | None = column_of(operand=step.operands[0], requirement=requirement)
    kind: NumberType | None = requirement.columns.get(name) if name else None
    if name is None or not isinstance(kind, FloatType) or not isinstance(step.result, WholeType):
        raise UnsupportedColumnsError(requirement.sql)
    text: str | None = values[name]
    if text is None:
        return Worked(number=None, too_large=False)
    number: int = rounded_into(
        value=float_of(text=text, kind=kind), rounding=step.settings[ROUNDING], kind=step.result
    )
    return Worked(number=Fraction(number), too_large=False)


def _decimal_of_column(*, step: Step, values: Values, requirement: Requirement) -> Worked:
    """A floating-point column cast to a decimal. NaN and infinity are as much past it as 1e300."""
    name: str | None = column_of(operand=step.operands[0], requirement=requirement)
    kind: NumberType | None = requirement.columns.get(name) if name else None
    if name is None or not isinstance(kind, FloatType) or not isinstance(step.result, DecimalType):
        raise UnsupportedColumnsError(requirement.sql)
    text: str | None = values[name]
    if text is None:
        return Worked(number=None, too_large=False)
    number: Fraction | None = text_as_decimal(
        value=float_of(text=text, kind=kind), scale=step.result.scale
    )
    return Worked(number=number, too_large=number is None or not _fits(step=step, number=number))


def _checked_column(*, step: Step, values: Values, requirement: Requirement) -> Worked:
    """What a check says of a column. A calculation there is not worked out."""
    (check,) = step.operands
    name: str | None = (
        column_of(operand=check.operands[0], requirement=requirement)
        if isinstance(check, Step)
        else None
    )
    if name is None or not isinstance(check, Step):
        raise UnsupportedColumnsError(requirement.sql)
    text: str | None = values[name]
    said: float | None = truth_of(step=check, number=None if text is None else float(text))
    return Worked(number=None if said is None else Fraction(said), too_large=False)


def truth_of(*, step: Step, number: float | None) -> float | None:
    """What a check says of a number: 1 for true and 0 for false."""
    if number is None:
        return 0.0 if step.settings[CHECKED_NULL] == FALSE else None
    if step.operation == IS_NAN:
        return float(math.isnan(number))
    is_infinite: bool = math.isinf(number)
    return float(is_infinite if step.operation == IS_INFINITE else math.isfinite(number))


def _whole_power(*, step: Step, exponent: int, result: WholeType) -> Fraction:
    """0 below zero, and the largest number of the type for every power past it."""
    if exponent < 0:
        return Fraction(0)
    largest: int = whole_limits(result)[1]
    return Fraction(min(step.settings[BASE] ** min(exponent, result.bits), largest))


def _whole(*, step: Step, numbers: list[Fraction]) -> Fraction:
    if step.operation == ABSOLUTE_WHOLE:
        return abs(numbers[0])
    if step.operation == NEGATE_WHOLE:
        return -numbers[0]
    if step.operation == CAST_WHOLE:
        return numbers[0]
    if step.operation == REPLACE_WHOLE:
        is_replaced: bool = numbers[0] == int(step.settings[REPLACED])
        return Fraction(step.settings[WITH]) if is_replaced else numbers[0]
    if step.operation == BUCKET:
        return Fraction(sum(bound <= numbers[0] for bound in numbers[1:]))
    if step.operation == WHOLE_POWER and isinstance(step.result, WholeType):
        return _whole_power(step=step, exponent=int(numbers[0]), result=step.result)
    if step.operation == COUNT_BITS:
        return Fraction((int(numbers[0]) % 2 ** step.settings[COUNTED]).bit_count())
    if step.operation in COMMON:
        first, second = (int(number) for number in numbers)
        is_divisor: bool = step.operation == COMMON_DIVISOR
        return Fraction(math.gcd(first, second) if is_divisor else math.lcm(first, second))
    if step.operation == ROUND_WHOLE:
        return signed_rounded(
            value=numbers[0], decimals=step.settings[DIGITS], rounding=step.settings[ROUNDING]
        )
    return _exact(step=step, numbers=numbers)


def _exact(*, step: Step, numbers: list[Fraction]) -> Fraction:
    left, right = numbers
    operation: str = WHOLE_OPERATIONS.get(step.operation, step.operation)
    if operation in (WHOLE_DIVIDE, REMAINDER):
        if operation == WHOLE_DIVIDE:
            return Fraction(math.trunc(left / right))
        return _signed_rest(
            sign=step.settings[REST_SIGN], rest=_rest(left=left, right=right), divisor=right
        )
    if operation == ADD:
        return left + right
    if operation == SUBTRACT:
        return left - right
    return left * right if operation == MULTIPLY else left / right


def _rest(*, left: Fraction | int, right: Fraction | int) -> Fraction:
    """What a divide cut to a whole number leaves, with the sign of `left`."""
    return Fraction(left - math.trunc(Fraction(left) / Fraction(right)) * right)


def _signed_rest(*, sign: str, rest: Fraction, divisor: Fraction) -> Fraction:
    """`rest` starts with the dividend's sign. Below zero, the others move it up by the divisor."""
    if rest >= 0 or sign == DIVIDEND_SIGN or (sign != NEVER_NEGATIVE and divisor < 0):
        return rest
    return rest + abs(divisor)


def fits_128(*, number: Fraction, kind: DecimalType) -> bool:
    """Whether signed 128 bits of its last decimals hold it."""
    return -HELD_128_LIMIT <= number * 10**kind.scale < HELD_128_LIMIT


def is_only_held(*, requirement: Requirement, values: Values) -> bool:
    """Whether every number past its digits is one that 128 bits hold, and there is one."""
    past: list[bool] = []
    for step in steps_of(requirement.asks):
        kind: object = step.result
        if not isinstance(kind, DecimalType):
            continue
        number: Fraction | None = worked_out(
            operand=step, values=values, requirement=requirement
        ).number
        if number is not None and is_unheld(answer=number, kind=kind):
            past.append(
                step.settings.get(STEPS) in (HELD_128, SIGNED_128)
                and fits_128(number=number, kind=kind)
            )
    return bool(past) and all(past)


def is_past_128(
    *,
    step: Step,
    sides: list[tuple[Fraction | None, bool]],
    values: Values,
    requirement: Requirement,
) -> bool:
    """Whether 128 bits do not hold the answer, or 38 digits a side that is lined up first."""
    number: Fraction | None = worked_out(
        operand=step, values=values, requirement=requirement
    ).number
    if number is None or not isinstance(step.result, DecimalType):
        return False
    if step.operation in (ADD, SUBTRACT) and any(
        side is not None and is_lined and is_unheld(answer=side, kind=step.result)
        for (side, _), is_lined in zip(
            sides, _lined_up_sides(step=step, requirement=requirement), strict=True
        )
    ):
        return True
    return not fits_128(number=number, kind=step.result)


def _lined_up_sides(*, step: Step, requirement: Requirement) -> list[bool]:
    """Which sides are given more decimals before they are added."""
    decimals: int = step.result.scale if isinstance(step.result, DecimalType) else 0
    kinds: list[object] = [kind_of(operand=side, requirement=requirement) for side in step.operands]
    return [isinstance(kind, DecimalType) and kind.scale < decimals for kind in kinds]

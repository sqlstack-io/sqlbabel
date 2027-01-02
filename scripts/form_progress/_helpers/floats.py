"""What a floating-point expression gives, worked out without any warehouse."""

from __future__ import annotations

import math
import sys
from dataclasses import replace
from fractions import Fraction

from scripts.form_progress._helpers.meaning import (
    divides_by_zero,
    truth_of,
    values_of,
    worked_out,
)
from scripts.form_progress._helpers.steps import constant_of, is_float_answer, kind_of
from scripts.form_progress.constants import (
    ABSOLUTE_FLOAT,
    ALWAYS,
    AS_FLOAT,
    AT_POLE,
    AT_ZERO,
    BELOW_ZERO,
    BUCKET_FLOAT,
    COSECANT,
    DIGITS,
    DIGITS_THEN_DIVIDE,
    DIVIDE_BY_ZERO,
    DIVIDED_PLUS_SIZE,
    ERROR,
    ERROR_EVEN_FOR_NULL,
    ERROR_UNLESS_NAN,
    EXACT_PLUS_DIVISOR,
    EXACT_RULE,
    FLOAT_CHECKS,
    FLOAT_DIVIDES,
    FLOAT_EXTREMES,
    FLOAT_OPERATIONS,
    FLOAT_REMAINDER,
    GAMMA,
    GIVES_FIRST,
    GREATEST_FLOAT,
    INFINITY_OR_ZERO,
    KEEPS_SIGN,
    LAST_BUCKET,
    LIST_ANSWERS,
    LOG_GAMMA,
    LOG_OF_ONE_PLUS,
    LONG_DIGITS,
    LONG_SIDE,
    LOWEST_FLOAT,
    MATHS_LIMITS,
    MINUS_ONE_AND_BELOW,
    NAN,
    NAN_WORD,
    NEGATE_FLOAT,
    NEGATIVE_ROOT,
    NULL_BELOW_ZERO,
    NULL_ON_ZERO,
    NULL_OR_ZERO,
    NULL_PAST,
    NULLS,
    ON_ZERO,
    OUT_OF_RANGE,
    PAST,
    POWER,
    REPLACE_FLOAT,
    REPLACES,
    ROUND_DECIMALS,
    ROUND_FLOAT,
    ROUND_TENS,
    ROUND_TO_BIGINT,
    ROUNDING,
    RULE,
    SAFE_ON_ZERO,
    SIGN,
    SIGN_FLOAT,
    SKIPPED,
    SQUARE_ROOT,
    TRUTH_AS_NUMBER,
    TRUTHS,
    WINS,
    WORKED_OUT,
    WRAPPED,
    ZERO,
    ZERO_EVEN_FOR_NULL,
)
from scripts.form_progress.exceptions import UnsupportedColumnsError
from scripts.form_progress.main.judging.is_within import is_within
from scripts.form_progress.main.judging.power_answer import power_answer
from scripts.form_progress.main.lists.worked_list import worked_list
from scripts.form_progress.models import Allowance, Requirement, Step, Worked, WorkedFloat
from scripts.form_progress.types import Answer, Operand, Row, Values
from scripts.form_requirements._helpers.floats import float_of, is_same_float
from scripts.form_requirements._helpers.rounded import rounded_float, sign_of
from scripts.form_requirements.constants import GAMMA_IS_ONE, NEAREST
from scripts.form_requirements.main.floats.as_float import as_float
from scripts.form_requirements.main.floats.float_result import float_result
from scripts.form_requirements.main.floats.maths_result import maths_result
from scripts.form_requirements.main.floats.remainder_steps import remainder_steps
from scripts.form_requirements.main.roundings.rounded_decimals import rounded_decimals
from scripts.form_requirements.main.roundings.rounded_into import rounded_into
from scripts.form_requirements.models import (
    DecimalType,
    FloatResult,
    FloatType,
    TruthType,
    WholeType,
)
from scripts.form_requirements.types import AnswerType


def float_answer(
    *, requirement: Requirement, row: Row, differences: frozenset[str] = frozenset()
) -> WorkedFloat:
    """The answer with every step as required, or as these known differences make it."""
    return worked_float(
        operand=requirement.asks,
        values=values_of(requirement=requirement, row=row),
        requirement=requirement,
        differences=differences,
    )


def is_answer(
    *,
    requirement: Requirement,
    answer: Answer,
    number: float | None,
    allowed: Allowance | None = None,
) -> bool:
    """Whether `answer` is this number in the source's width, or as near it as allowed."""
    if not isinstance(answer, str) or number is None:
        return answer is None and number is None
    asked: AnswerType | None = kind_of(operand=requirement.asks, requirement=requirement)
    if isinstance(asked, (TruthType, WholeType)):
        digit: str | None = TRUTHS.get(answer) if isinstance(asked, TruthType) else answer
        return digit == str(int(number))
    kind: FloatType = _float_type(operand=requirement.asks, requirement=requirement)
    found: float = float_of(text=answer, kind=kind)
    if allowed and allowed.steps and is_within(left=found, right=number, allowed=allowed):
        return True
    return is_same_float(left=found, right=float_of(text=repr(number), kind=kind))


def worked_float(
    *,
    operand: Operand,
    values: Values,
    requirement: Requirement,
    differences: frozenset[str] = frozenset(),
    flipped: frozenset[Step] = frozenset(),
) -> WorkedFloat:
    """One part's answer. True is 1, false is 0. A zero of a `flipped` step has the other sign."""
    worked: WorkedFloat = _worked(
        operand=operand,
        values=values,
        requirement=requirement,
        differences=differences,
        flipped=flipped,
    )
    if operand in flipped and worked.number == 0:
        return replace(worked, number=-worked.number)
    return worked


def written_float(*, operand: Operand, requirement: Requirement) -> float | None:
    """The floating-point number that one written in the query becomes. `None` for any other."""
    written: str | None = constant_of(operand)
    if written is None or written in requirement.columns:
        return None
    return worked_float(operand=operand, values={}, requirement=requirement).number


def number_of(
    *, operand: Operand, values: Values, requirement: Requirement
) -> Fraction | float | None:
    """What one side gives, in floating point where that is its type."""
    if is_float_answer(operand=operand, requirement=requirement):
        return worked_float(operand=operand, values=values, requirement=requirement).number
    return worked_out(operand=operand, values=values, requirement=requirement).number


def is_over_zero_at(*, step: Step, values: Values, requirement: Requirement) -> bool:
    """Whether it fails there. NULL over zero is NULL, and a safe divide never fails."""
    if step.operation in FLOAT_DIVIDES:
        return (
            DIVIDE_BY_ZERO
            in worked_float(operand=step, values=values, requirement=requirement).errors
        )
    if step.settings[ON_ZERO] not in (ERROR, ERROR_EVEN_FOR_NULL):
        return False
    dividend, divisor = (
        worked_out(operand=one, values=values, requirement=requirement).number
        for one in step.operands
    )
    return dividend is not None and divisor == 0


def _rest(*, step: Step, numbers: list[float], kind: FloatType, before: WorkedFloat) -> WorkedFloat:
    """A remainder. Its divide fails past the limits only where every step does."""
    left, right = numbers
    rule: str = step.settings[RULE]
    if rule == DIVIDED_PLUS_SIZE and right == float(LOWEST_FLOAT) and right < left < 0:
        return replace(before, number=None, errors=before.errors | {OUT_OF_RANGE})
    worked: tuple[FloatResult, ...] = remainder_steps(
        left=left,
        right=right,
        kind=kind,
        is_exact=rule in (EXACT_RULE, EXACT_PLUS_DIVISOR),
        moves_up=rule in (EXACT_PLUS_DIVISOR, DIVIDED_PLUS_SIZE),
    )
    setting: str = step.settings[PAST]
    counted: tuple[FloatResult, ...] = worked if setting == ERROR else worked[1:]
    fails: bool = any(
        one.past and _fails_past(setting=setting, number=one.number) for one in counted
    )
    return replace(
        before,
        number=worked[-1].number,
        errors=before.errors | {OUT_OF_RANGE} if fails else before.errors,
        past=before.past or any(one.past for one in worked),
    )


def _root(*, step: Step, number: float) -> tuple[float | None, frozenset[str]]:
    """A square root. Below zero it fails, is NULL or is NaN, as the step says."""
    if number >= 0 or math.isnan(number):
        return math.sqrt(number), frozenset()
    if step.settings[BELOW_ZERO] == ERROR:
        return None, frozenset({NEGATIVE_ROOT})
    return None if step.settings[BELOW_ZERO] == NULL_BELOW_ZERO else math.nan, frozenset()


def _rounded(*, step: Step, number: float) -> float:
    """To a whole number, or to decimals or tens as the warehouse's own function does it."""
    keeps_sign: bool = step.settings[ZERO] == KEEPS_SIGN
    if step.operation == ROUND_FLOAT:
        return rounded_float(value=number, rounding=step.settings[ROUNDING], keeps_sign=keeps_sign)
    cut: float = rounded_decimals(
        value=number,
        decimals=step.settings[DIGITS],
        rule=step.settings[RULE],
        rounding=step.settings[ROUNDING],
    )
    return cut if cut or keeps_sign else 0.0


def _into_bigint(*, step: Step, number: float | None) -> float | None:
    """A whole number, which floating point holds exactly for every answer."""
    if number is None or not isinstance(step.result, WholeType):
        return None
    return rounded_into(value=number, rounding=step.settings[ROUNDING], kind=step.result)


def _bounds_reached(*, step: Step, number: float | None) -> float | None:
    """How many bounds are not above the number. 0 and -0 are the same one."""
    bounds: list[float] = [float(str(bound)) for bound in step.operands[1:]]
    if number is None:
        return None
    if math.isnan(number):
        return float(len(bounds)) if step.settings[NAN] == LAST_BUCKET else None
    return float(sum(bound <= number for bound in bounds))


def _maths(*, step: Step, numbers: list[float], kind: FloatType) -> WorkedFloat:
    """A maths function. Its last digits are certain where a rule gives the answer."""
    if step.operation == COSECANT and not numbers[0] and step.settings[AT_ZERO] == ERROR:
        return WorkedFloat(
            number=None, errors=frozenset({DIVIDE_BY_ZERO}), past=False, too_large=False
        )
    if step.operation == COSECANT and not numbers[0] and step.settings[AT_ZERO] == NULL_PAST:
        return WorkedFloat(number=None, errors=frozenset(), past=False, too_large=False)
    if step.operation in (GAMMA, LOG_GAMMA) and _is_pole(numbers[0]):
        return _at_pole(step=step, number=numbers[0])
    is_below: bool = step.operation == LOG_OF_ONE_PLUS and numbers[0] <= -1
    if is_below and step.settings[MINUS_ONE_AND_BELOW] == NULL_PAST:
        return WorkedFloat(number=None, errors=frozenset(), past=False, too_large=False)
    found: FloatResult = maths_result(function=step.operation, numbers=numbers, kind=kind)
    if found.past and _is_null_past(step=step, number=found.number):
        return WorkedFloat(number=None, errors=frozenset(), past=False, too_large=False)
    fails: bool = found.past and _fails_past(setting=step.settings[PAST], number=found.number)
    is_one: bool = step.operation == GAMMA and numbers[0] in GAMMA_IS_ONE
    is_certain: bool = is_one or not all(numbers) or not math.isfinite(found.number)
    return WorkedFloat(
        number=found.number,
        errors=frozenset({OUT_OF_RANGE}) if fails else frozenset(),
        past=found.past,
        too_large=False,
        base=None if is_certain else numbers[0],
        function=None if is_certain else step.operation,
        steps_past=_steps_past(numbers) if step.operation == LONG_SIDE and found.past else None,
    )


def _is_pole(number: float) -> bool:
    """Where gamma has no value: zero, a whole number below it, and minus infinity."""
    return number == -math.inf or (number <= 0 and number.is_integer())


def _at_pole(*, step: Step, number: float) -> WorkedFloat:
    """What `at_pole` says. The logarithm for minus infinity never fails."""
    is_log: bool = step.operation == LOG_GAMMA
    if step.settings[AT_POLE] == ERROR and not (is_log and math.isinf(number)):
        return WorkedFloat(
            number=None, errors=frozenset({OUT_OF_RANGE}), past=False, too_large=False
        )
    answer: float = math.inf if is_log else math.copysign(math.inf, number)
    return WorkedFloat(
        number=answer if is_log or not number else math.nan,
        errors=frozenset(),
        past=False,
        too_large=False,
    )


def _steps_past(sides: list[float]) -> int | None:
    """How many steps past the largest number the long side is, up to the most ever measured."""
    if not all(math.isfinite(side) for side in sides):
        return None
    square: Fraction = sum((Fraction(side) ** 2 for side in sides), Fraction(0))
    largest: Fraction = Fraction(sys.float_info.max)
    step: Fraction = Fraction(math.ulp(sys.float_info.max))
    most: int = max(MATHS_LIMITS[LONG_SIDE].values())
    return next((n for n in range(1, most + 1) if square <= (largest + n * step) ** 2), None)


def _from_exact(
    *, step: Step, values: Values, requirement: Requirement, differences: frozenset[str]
) -> WorkedFloat:
    """An exact number, or an exact calculation, turned into floating point."""
    (operand,) = step.operands
    exact: Worked = worked_out(
        operand=operand,
        values=values,
        requirement=requirement,
        wraps=WRAPPED not in differences,
    )
    errors: frozenset[str] = frozenset({OUT_OF_RANGE}) if exact.too_large else frozenset()
    if divides_by_zero(operand=operand, values=values, requirement=requirement):
        errors |= {DIVIDE_BY_ZERO}
    if step.operation == SIGN:
        return WorkedFloat(
            number=None if exact.number is None else float(sign_of(exact.number)),
            errors=errors,
            past=False,
            too_large=exact.too_large,
        )
    source: object = kind_of(operand=operand, requirement=requirement)
    rule: str = step.settings[RULE]
    if LONG_DIGITS in differences and rule != NEAREST:
        rule = DIGITS_THEN_DIVIDE
    return WorkedFloat(
        number=None
        if exact.number is None
        else as_float(
            value=exact.number,
            decimals=source.scale if isinstance(source, DecimalType) else 0,
            rule=rule,
            kind=_float_type(operand=step, requirement=requirement),
        ),
        errors=errors,
        past=False,
        too_large=exact.too_large,
    )


def _replaced(*, step: Step, sides: list[WorkedFloat]) -> WorkedFloat:
    """The first side or its replacement. A failure of the first is never replaced."""
    first, other = sides
    number: float | None = first.number
    is_replaced: bool = number is not None and math.isnan(number)
    if step.settings[REPLACES] != NAN_WORD:
        is_replaced = number is None or not math.isfinite(number)
    is_replaced = is_replaced and not (first.errors and number is None)
    counts: bool = is_replaced or step.settings[WORKED_OUT] == ALWAYS
    return WorkedFloat(
        number=other.number if is_replaced else number,
        errors=first.errors | (other.errors if counts else frozenset()),
        past=first.past or (is_replaced and other.past),
        too_large=first.too_large or (counts and other.too_large),
    )


def _answers_beside_null(*, step: Step, sides: list[WorkedFloat]) -> bool:
    return step.settings[NULLS] == SKIPPED or all(side.number is not None for side in sides)


def _first_extreme(*, step: Step, numbers: list[float]) -> float | None:
    """The first of the greatest or least numbers, so 0 beside -0 keeps the sign it comes with."""
    if step.settings[NAN] == GIVES_FIRST and any(math.isnan(number) for number in numbers):
        return numbers[0]
    ordered: list[float] = [number for number in numbers if not math.isnan(number)]
    if len(ordered) < len(numbers) and (step.settings[NAN] == WINS or not ordered):
        return math.nan
    if not ordered:
        return None
    return max(ordered) if step.operation == GREATEST_FLOAT else min(ordered)


def _without_size_or_sign(*, step: Step, number: float) -> float:
    """The size of a floating-point number, or its sign with what the step says of NaN and -0."""
    if step.operation == ABSOLUTE_FLOAT:
        return math.fabs(number)
    if math.isnan(number):
        return number if step.operation == SIGN_FLOAT else float(step.settings[NAN])
    if number == 0 and step.settings.get(ZERO) == KEEPS_SIGN:
        return number
    return float(sign_of(number))


def _is_identity(*, base: float, exponent: float) -> bool:
    """Whether a rule gives the power, so no digits are worked out and none may be off."""
    return (
        exponent == 0
        or abs(base) in (0, 1)
        or not (math.isfinite(base) and math.isfinite(exponent))
    )


def _fails_on_zero(*, step: Step, numbers: list[float]) -> bool:
    dividend, divisor = numbers
    setting: str = step.settings[ON_ZERO]
    return divisor == 0 and (
        setting == ERROR or (setting == ERROR_UNLESS_NAN and not math.isnan(dividend))
    )


def _is_safe_on_zero(*, step: Step, sides: list[WorkedFloat]) -> bool:
    """Whether a divide gives NULL or 0 here for its divisor. NULL over anything is NULL."""
    dividend, divisor = (side.number for side in sides)
    setting: str = step.settings[ON_ZERO]
    if dividend is None or setting not in SAFE_ON_ZERO:
        return False
    return divisor == 0 or (divisor is None and setting == ZERO_EVEN_FOR_NULL)


def _is_null_past(*, step: Step, number: float) -> bool:
    return step.settings[PAST] == NULL_OR_ZERO and math.isinf(number)


def _fails_past(*, setting: str, number: float) -> bool:
    return setting not in (INFINITY_OR_ZERO, NULL_OR_ZERO) and (
        setting == ERROR or math.isinf(number)
    )


def _float_type(*, operand: Operand, requirement: Requirement) -> FloatType:
    kind: object = kind_of(operand=operand, requirement=requirement)
    if not isinstance(kind, FloatType):
        raise UnsupportedColumnsError(requirement.sql)
    return kind


def _worked(
    *,
    operand: Operand,
    values: Values,
    requirement: Requirement,
    differences: frozenset[str],
    flipped: frozenset[Step],
) -> WorkedFloat:
    if isinstance(operand, Step) and operand.operation in (*FLOAT_CHECKS, TRUTH_AS_NUMBER):
        checked: WorkedFloat = worked_float(
            operand=operand.operands[0],
            values=values,
            requirement=requirement,
            differences=differences,
            flipped=flipped,
        )
        failed: bool = bool(checked.errors) and checked.number is None
        if failed or operand.operation == TRUTH_AS_NUMBER:
            return checked
        said: float | None = truth_of(step=operand, number=checked.number)
        return replace(checked, number=said, base=None, function=None)
    if isinstance(operand, Step) and operand.operation in (BUCKET_FLOAT, ROUND_TO_BIGINT):
        inside: WorkedFloat = worked_float(
            operand=operand.operands[0],
            values=values,
            requirement=requirement,
            differences=differences,
            flipped=flipped,
        )
        reached: float | None = (
            _bounds_reached(step=operand, number=inside.number)
            if operand.operation == BUCKET_FLOAT
            else _into_bigint(step=operand, number=inside.number)
        )
        return replace(inside, number=reached, base=None, function=None)
    if isinstance(operand, Step) and operand.operation in LIST_ANSWERS:
        return worked_list(step=operand, values=values)
    kind: FloatType = _float_type(operand=operand, requirement=requirement)
    if not isinstance(operand, Step):
        text: str | None = values.get(operand, operand)
        number: float | None = None if text is None else float_of(text=text, kind=kind)
        return WorkedFloat(number=number, errors=frozenset(), past=False, too_large=False)
    if operand.operation in (AS_FLOAT, SIGN) and not isinstance(
        kind_of(operand=operand.operands[0], requirement=requirement), FloatType
    ):
        return _from_exact(
            step=operand, values=values, requirement=requirement, differences=differences
        )
    sides: list[WorkedFloat] = [
        worked_float(
            operand=one,
            values=values,
            requirement=requirement,
            differences=differences,
            flipped=flipped,
        )
        for one in operand.operands
    ]
    if operand.operation == REPLACE_FLOAT:
        return _replaced(step=operand, sides=sides)
    numbers: list[float] = [side.number for side in sides if side.number is not None]
    errors: frozenset[str] = frozenset().union(*(side.errors for side in sides))
    past: bool = any(side.past for side in sides)
    too_large: bool = any(side.too_large for side in sides)
    if operand.operation in FLOAT_EXTREMES:
        kept: list[float] = numbers if _answers_beside_null(step=operand, sides=sides) else []
        found_first: float | None = _first_extreme(step=operand, numbers=kept)
        return WorkedFloat(number=found_first, errors=errors, past=past, too_large=too_large)
    if operand.operation in FLOAT_DIVIDES and _is_safe_on_zero(step=operand, sides=sides):
        return WorkedFloat(
            number=None if operand.settings[ON_ZERO] == NULL_ON_ZERO else 0.0,
            errors=errors,
            past=past,
            too_large=too_large,
        )
    if len(numbers) != len(sides):
        return WorkedFloat(number=None, errors=errors, past=past, too_large=too_large)
    if operand.operation in (AS_FLOAT, NEGATE_FLOAT):
        return WorkedFloat(
            number=-numbers[0]
            if operand.operation == NEGATE_FLOAT
            else float_of(text=repr(numbers[0]), kind=kind),
            errors=errors,
            past=past,
            too_large=too_large,
        )
    if operand.operation in (ABSOLUTE_FLOAT, SIGN, SIGN_FLOAT):
        return WorkedFloat(
            number=_without_size_or_sign(step=operand, number=numbers[0]),
            errors=errors,
            past=past,
            too_large=too_large,
        )
    if operand.operation == SQUARE_ROOT:
        root, root_errors = _root(step=operand, number=numbers[0])
        errors |= root_errors
        return WorkedFloat(number=root, errors=errors, past=past, too_large=too_large)
    if operand.operation == POWER:
        power, failure = power_answer(step=operand, base=numbers[0], exponent=numbers[1], kind=kind)
        if power is None or (power.past and _is_null_past(step=operand, number=power.number)):
            return WorkedFloat(number=None, errors=errors, past=past, too_large=too_large)
        if failure:
            errors |= {failure}
        elif power.past and _fails_past(setting=operand.settings[PAST], number=power.number):
            errors |= {OUT_OF_RANGE}
        return WorkedFloat(
            number=None if failure else power.number,
            errors=errors,
            past=past or power.past,
            too_large=too_large,
            base=None if _is_identity(base=numbers[0], exponent=numbers[1]) else numbers[0],
        )
    if operand.operation in MATHS_LIMITS:
        found_maths: WorkedFloat = _maths(step=operand, numbers=numbers, kind=kind)
        return replace(
            found_maths,
            errors=errors | found_maths.errors,
            past=past or found_maths.past,
            too_large=too_large,
        )
    if operand.operation in (ROUND_FLOAT, ROUND_DECIMALS, ROUND_TENS):
        cut: float = float_of(text=repr(_rounded(step=operand, number=numbers[0])), kind=kind)
        return WorkedFloat(number=cut, errors=errors, past=past, too_large=too_large)
    if operand.operation in FLOAT_DIVIDES and _fails_on_zero(step=operand, numbers=numbers):
        errors |= {DIVIDE_BY_ZERO}
        return WorkedFloat(number=None, errors=errors, past=past, too_large=too_large)
    if operand.operation == FLOAT_REMAINDER:
        return _rest(
            step=operand,
            numbers=numbers,
            kind=kind,
            before=WorkedFloat(number=None, errors=errors, past=past, too_large=too_large),
        )
    found: FloatResult = float_result(
        operator=FLOAT_OPERATIONS[operand.operation], left=numbers[0], right=numbers[1], kind=kind
    )
    if found.past and _is_null_past(step=operand, number=found.number):
        return WorkedFloat(number=None, errors=errors, past=past, too_large=too_large)
    if found.past and _fails_past(setting=operand.settings[PAST], number=found.number):
        errors |= {OUT_OF_RANGE}
    return WorkedFloat(
        number=found.number, errors=errors, past=past or found.past, too_large=too_large
    )

"""The operations inside an expression, the type of each part, and how ClickHouse does one."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress.constants import (
    ABSOLUTE,
    ABSOLUTE_FLOAT,
    ADD,
    ANSWERS_TOO_LARGE,
    AS_DECIMAL,
    AS_FLOAT,
    BUCKET_FLOAT,
    CAST_DECIMAL,
    DIVIDES,
    FLOAT_DIVIDES,
    MULTIPLE_BELOW,
    MULTIPLY,
    NEGATE,
    NEGATE_FLOAT,
    NULL_ON_ZERO,
    ON_ZERO,
    PAST,
    POWER,
    REST_SIGN,
    ROUND,
    ROUND_TO_BIGINT,
    ROUNDED_DOWN,
    SAFE_ON_ZERO,
    SIGNED_128,
    STEPS,
    SUM_WRAPS,
    TEXT,
    TRUTH,
    TRUTH_AS_NUMBER,
    WRAPPED,
    WRAPPED_PMOD,
    WRAPPED_ROUNDING,
    WRAPS,
    WRAPS_BEFORE_CUT,
    ZERO_TO_NEGATIVE,
)
from scripts.form_progress.exceptions import UnsupportedColumnsError
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand
from scripts.form_requirements._helpers.floats import float_name, list_name
from scripts.form_requirements._helpers.wholes import whole_name
from scripts.form_requirements.constants import SIGNED_128_LIMIT, STORAGE_BITS
from scripts.form_requirements.models import (
    DecimalType,
    FloatType,
    ListType,
    TextType,
    TruthType,
    WholeType,
)
from scripts.form_requirements.types import AnswerType


def steps_of(operand: Operand) -> tuple[Step, ...]:
    """Every operation, the outer ones first."""
    if not isinstance(operand, Step):
        return ()
    found: list[Step] = [operand]
    for one in operand.operands:
        found += steps_of(one)
    return tuple(found)


def kind_of(*, operand: Operand, requirement: Requirement) -> AnswerType | None:
    """`None` when the values decide it."""
    if not isinstance(operand, Step):
        return requirement.columns.get(operand, requirement.constant_type)
    if operand.operation in (NEGATE, NEGATE_FLOAT, ABSOLUTE_FLOAT):
        return kind_of(operand=operand.operands[0], requirement=requirement)
    return operand.answer_type or operand.result


def is_float_answer(*, operand: Operand, requirement: Requirement) -> bool:
    """Whether it comes of floating point: a number, a check of one, its bucket or its BIGINT."""
    kind: AnswerType | None = kind_of(operand=operand, requirement=requirement)
    is_number: bool = isinstance(operand, Step) and operand.operation in (
        TRUTH_AS_NUMBER,
        BUCKET_FLOAT,
        ROUND_TO_BIGINT,
    )
    return is_number or isinstance(kind, (FloatType, TruthType))


def decimal_of(*, operand: Operand, requirement: Requirement) -> DecimalType:
    """The operand's type, which must be a decimal's."""
    kind: AnswerType | None = kind_of(operand=operand, requirement=requirement)
    if not isinstance(kind, DecimalType):
        raise UnsupportedColumnsError(requirement.sql)
    return kind


def shape_of(kind: AnswerType) -> list[int] | str:
    """A type as the files here write it: digits and decimals, or a name such as `int64`."""
    if isinstance(kind, TextType):
        return TEXT
    if isinstance(kind, TruthType):
        return TRUTH
    if isinstance(kind, FloatType):
        return float_name(kind)
    if isinstance(kind, ListType):
        return list_name(kind)
    return whole_name(kind) if isinstance(kind, WholeType) else [kind.precision, kind.scale]


def answers_on_zero(step: Step) -> bool:
    """Whether it divides and gives NULL or zero for a zero divisor."""
    return step.operation in (*DIVIDES, *FLOAT_DIVIDES) and step.settings[ON_ZERO] in (
        *SAFE_ON_ZERO,
        *ANSWERS_TOO_LARGE,
    )


def passes_failures_on(step: Step) -> bool:
    """Whether it gives an answer where it would fail, but never for a failure of its operands."""
    return answers_on_zero(step) or (
        step.operation == POWER and step.settings[ZERO_TO_NEGATIVE] == NULL_ON_ZERO
    )


def divides_wholes(*, step: Step, requirement: Requirement) -> bool:
    """Whether both sides of a divide are whole numbers."""
    return all(
        isinstance(kind_of(operand=side, requirement=requirement), WholeType)
        for side in step.operands
    )


def column_of(*, operand: Operand, requirement: Requirement) -> str | None:
    """The column an operand is, on its own or turned into another type."""
    if isinstance(operand, Step):
        if operand.operation not in (AS_DECIMAL, CAST_DECIMAL, AS_FLOAT):
            return None
        return column_of(operand=operand.operands[0], requirement=requirement)
    return operand if operand in requirement.columns else None


def constant_of(operand: Operand) -> str | None:
    """The number written there, on its own or as floating point. Not for a column."""
    if isinstance(operand, Step):
        return constant_of(operand.operands[0]) if operand.operation == AS_FLOAT else None
    return operand


def can_be_odd(exponent: Operand) -> bool:
    """Whether it can be an odd whole number. Only one written in the query is known not to be."""
    written: str | None = constant_of(exponent)
    try:
        number: Fraction = Fraction(written or "")
    except ValueError:
        return True
    return number.denominator == 1 and bool(number.numerator % 2)


def names_of_wrong_answers(requirement: Requirement) -> set[str]:
    """The differences that must be named where the warehouse's own answer can be a wrong number."""
    found: set[str] = set()
    for step in steps_of(requirement.asks):
        if step.operation == ROUND:
            if step.settings[PAST] in (WRAPS, WRAPS_BEFORE_CUT):
                found.add(WRAPPED_ROUNDING)
        elif step.settings.get(PAST) == WRAPS or step.settings.get(STEPS) == SIGNED_128:
            found.add(WRAPPED)
        if step.settings.get(PAST) == MULTIPLE_BELOW:
            found.add(ROUNDED_DOWN)
        if step.settings.get(REST_SIGN) == SUM_WRAPS:
            found.add(WRAPPED_PMOD)
    return found


def signed_128(*, step: Step, numbers: list[Fraction], scales: list[int]) -> Fraction:
    """In signed 128 bits, lining up decimals and multiplying wrap round, but not adding."""
    left, right = numbers
    if step.operation == MULTIPLY:
        product: int = int(left * 10 ** scales[0]) * int(right * 10 ** scales[1])
        return Fraction(_wrapped(product), 10 ** sum(scales))
    unit: int = 10 ** max(scales)
    first, second = _wrapped(int(left * unit)), _wrapped(int(right * unit))
    total: int = first + second if step.operation == ADD else first - second
    if not -SIGNED_128_LIMIT <= total < SIGNED_128_LIMIT:
        raise OverflowError
    return Fraction(total, unit)


def negated(*, number: Fraction, kind: DecimalType) -> Fraction:
    """On ClickHouse, the smallest number the type's storage holds comes back unchanged."""
    bits: int = next(bits for digits, bits in STORAGE_BITS.items() if kind.precision <= digits)
    is_smallest: bool = number * 10**kind.scale == -(2 ** (bits - 1))
    return number if is_smallest else -number


def _wrapped(number: int) -> int:
    return (number + SIGNED_128_LIMIT) % (2 * SIGNED_128_LIMIT) - SIGNED_128_LIMIT


def decimal_kept(step: Step) -> DecimalType | None:
    """The decimal type of a step's answer. A sign step keeps its operand's."""
    (first, *_) = step.operands
    if step.operation in (NEGATE, ABSOLUTE) and isinstance(first, Step):
        return decimal_kept(first)
    return step.result if isinstance(step.result, DecimalType) else None

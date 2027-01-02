"""The input rows one operation must be answered on."""

from __future__ import annotations

import math
from decimal import Decimal
from fractions import Fraction
from itertools import product

from scripts.form_progress._helpers.meaning import kept_elsewhere
from scripts.form_progress._helpers.steps import column_of, constant_of, kind_of, steps_of
from scripts.form_progress.constants import (
    ADD,
    AS_DECIMAL,
    AS_FLOAT,
    BESIDE_REMAINDER,
    BESIDE_ROUNDED,
    BIGINT_LIMIT,
    CAST_DECIMAL,
    CAST_FLOAT,
    CLICKHOUSE,
    COUNTED,
    DIGITS,
    DIVIDE,
    FLOAT_EXTREMES,
    FLOAT_OPERATIONS,
    FLOAT_REMAINDER,
    GREATEST_FLOAT,
    LENGTH_OF,
    LIST_PRODUCT,
    MULTIPLY,
    ROUND,
    ROUND_DECIMALS,
    ROUND_FLOAT,
    ROUND_TENS,
    ROUNDING,
    SUBTRACT,
    WHOLE_OPERATIONS,
    WHOLE_POWER,
)
from scripts.form_progress.exceptions import UnsupportedColumnsError
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand, Row
from scripts.form_requirements._helpers.decimals import decimal_text, largest_steps
from scripts.form_requirements._helpers.floats import float_of, is_same_float
from scripts.form_requirements._helpers.nearest import nearest_to
from scripts.form_requirements._helpers.wholes import holds, whole_limits
from scripts.form_requirements.constants import (
    LISTS,
    PRODUCT_LISTS,
    QUOTIENT,
    SQUARED_LISTS,
    SUM_OF_SQUARES,
    TOWARD_ZERO,
    WHOLE_TENS,
)
from scripts.form_requirements.main.decimals.decimal_extremes import decimal_extremes
from scripts.form_requirements.main.decimals.divide_cases import divide_cases
from scripts.form_requirements.main.decimals.product_pairs import product_pairs
from scripts.form_requirements.main.decimals.storage_edges import storage_edges
from scripts.form_requirements.main.decimals.sum_pairs import sum_pairs
from scripts.form_requirements.main.decimals.turning_points import turning_points
from scripts.form_requirements.main.floats.decimal_edges import decimal_edges
from scripts.form_requirements.main.floats.first_ties import first_ties
from scripts.form_requirements.main.floats.float_extremes import float_extremes
from scripts.form_requirements.main.floats.float_pairs import float_pairs
from scripts.form_requirements.main.floats.float_rounding import float_rounding
from scripts.form_requirements.main.floats.list_extremes import list_extremes
from scripts.form_requirements.main.roundings.decimal_cuts import decimal_cuts
from scripts.form_requirements.main.roundings.decimal_halves import decimal_halves
from scripts.form_requirements.main.roundings.halfway_steps import halfway_steps
from scripts.form_requirements.main.roundings.inner_rounding_cases import inner_rounding_cases
from scripts.form_requirements.main.roundings.rounded_pairs import rounded_pairs
from scripts.form_requirements.main.roundings.rounded_products import rounded_products
from scripts.form_requirements.main.roundings.tens_edges import tens_edges
from scripts.form_requirements.main.wholes.whole_extremes import whole_extremes
from scripts.form_requirements.main.wholes.whole_pairs import whole_pairs
from scripts.form_requirements.models import (
    DecimalType,
    DivideCase,
    FloatType,
    ListType,
    NestedDivide,
    RoundingPair,
    WholeType,
)
from scripts.form_requirements.types import AnswerType, NumberType


def extreme_values(*, requirement: Requirement, name: str) -> tuple[str | None, ...]:
    """The values one column must be tested on whatever it is used for."""
    kind: NumberType = requirement.columns[name]
    if isinstance(kind, ListType):
        steps: tuple[Step, ...] = steps_of(requirement.asks)
        multiplies: bool = any(step.operation == LIST_PRODUCT for step in steps)
        squares: bool = any(step.settings.get(LENGTH_OF) == SUM_OF_SQUARES for step in steps)
        return list_extremes(
            lists=(*LISTS, *PRODUCT_LISTS * multiplies, *SQUARED_LISTS * squares),
            holds_null=requirement.warehouse != CLICKHOUSE,
        )
    if isinstance(kind, FloatType):
        return float_extremes(kind)
    if isinstance(kind, DecimalType):
        return tuple(extreme.value for extreme in decimal_extremes(kind))
    beside: tuple[DecimalType, ...] = tuple(
        step.result
        for step in steps_of(requirement.asks)
        if step.operation == AS_DECIMAL
        and step.operands[0] == name
        and isinstance(step.result, DecimalType)
    )
    return tuple(extreme.value for extreme in whole_extremes(kind=kind, beside=beside))


def float_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """The rows of a floating-point operation, or of a number turned into floating point."""
    names: list[str] = list(requirement.columns)
    places: list[int | None] = [
        names.index(name) if (name := column_of(operand=one, requirement=requirement)) else None
        for one in step.operands
    ]
    if step.operation == AS_FLOAT:
        return _halfway_rows(requirement=requirement, step=step, place=places[0])
    if step.operation == ROUND and CAST_FLOAT in [one.operation for one in steps_of(step)]:
        (kind,) = (one for one in requirement.columns.values() if isinstance(one, FloatType))
        return [(value,) for value in decimal_edges(digits=step.settings[DIGITS], kind=kind)]
    if step.operation == ROUND_DECIMALS:
        return _decimals_rows(requirement=requirement, step=step)
    if step.operation == ROUND_TENS:
        return _tens_rows(requirement=requirement, step=step)
    if step.operation == ROUND_FLOAT:
        return _float_rounding_rows(requirement=requirement, step=step)
    operator: str = FLOAT_OPERATIONS.get(step.operation, "")
    floats: bool = all(isinstance(kind, FloatType) for kind in requirement.columns.values())
    if not operator or not floats or not isinstance(step.result, FloatType):
        return []
    rows: list[Row] = []
    if len(names) == 1 and None in places and places != [None, None]:
        written: str | None = constant_of(step.operands[places.index(None)])
        if written and operator in (MULTIPLY, QUOTIENT):
            rows = [
                (value,)
                for value in turning_points(
                    operator=operator, constant=Fraction(written), kind=step.result
                )
            ]
    elif len(names) > 1 and None not in places:
        rows = [
            pair if places == [0, 1] else (pair[1], pair[0])
            for pair in float_pairs(operator=operator, kind=step.result)
        ]
    return [row for row in rows if are_held(requirement=requirement, row=row)]


def _float_rounding_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """The rows of a rounded column, of one scaled by a number, or of a sum or quotient."""
    names: list[str] = list(requirement.columns)
    kinds: list[NumberType] = list(requirement.columns.values())
    (operand,) = step.operands
    name: str | None = column_of(operand=operand, requirement=requirement)
    if name:
        kind: NumberType = requirement.columns[name]
        values: tuple[str, ...] = float_rounding(kind) if isinstance(kind, FloatType) else ()
        if len(names) == 1:
            return [(value,) for value in values]
        pairs: list[tuple[str, str]] = list(product(BESIDE_ROUNDED, values))
        return [(one, other) if name == names[1] else (other, one) for one, other in pairs]
    if not isinstance(operand, Step) or kinds[0] != kinds[-1]:
        return []
    if operand.operation == AS_FLOAT and isinstance(step.result, FloatType):
        ties: list[Row] = [(str(number),) for number in first_ties(kind=step.result)]
        return [
            row for row in ties if len(names) == 1 and are_held(requirement=requirement, row=row)
        ]
    sides: list[str | None] = [
        column_of(operand=one, requirement=requirement) for one in operand.operands
    ]
    operator: str = FLOAT_OPERATIONS.get(operand.operation, "")
    scales: bool = operator in (MULTIPLY, QUOTIENT) and sides == [*names, None]
    if scales and isinstance(kinds[0], FloatType):
        written: str | None = constant_of(operand.operands[1])
        products: tuple[str, ...] = (
            rounded_products(operator=operator, constant=Fraction(written), kind=kinds[0])
            if written
            else ()
        )
        return [(value,) for value in products]
    if sides != names:
        return []
    return list(rounded_pairs(operator=operator, kind=kinds[0]))


def _decimals_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """The halves or cuts in the first column beside 1, which moves none, or a whole one's ties."""
    kinds: list[NumberType] = list(requirement.columns.values())
    if isinstance(kinds[0], WholeType) and len(kinds) == 1 and isinstance(step.result, FloatType):
        ties: list[Row] = [(str(number),) for number in first_ties(kind=step.result)]
        return [row for row in ties if are_held(requirement=requirement, row=row)]
    if not isinstance(kinds[0], FloatType) or kinds[0] != kinds[-1]:
        return []
    beside: tuple[str, ...] = (repr(float(1)),) * (len(kinds) - 1)
    digits: int = step.settings[DIGITS]
    rounding: str = step.settings[ROUNDING]
    values: tuple[str, ...] = (
        decimal_cuts(decimals=digits, kind=kinds[0])
        if rounding == TOWARD_ZERO
        else decimal_halves(decimals=digits, kind=kinds[0], rounding=rounding)
    )
    return [(value, *beside) for value in values]


def _tens_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """The edges of the first column, or whole numbers that floating point moves over a half."""
    kinds: list[NumberType] = list(requirement.columns.values())
    alone: bool = column_of(operand=step.operands[0], requirement=requirement) is not None
    beside: tuple[str, ...] = (repr(float(alone)),) * (len(kinds) - 1)
    if isinstance(kinds[0], FloatType) and kinds[0] == kinds[-1]:
        return [
            (value, *beside)
            for value in tens_edges(tens=-step.settings[DIGITS], rounding=step.settings[ROUNDING])
        ]
    rows: list[Row] = []
    for number in WHOLE_TENS:
        rows += [(str(number),), (str(-number),)]
    return [row for row in rows if not beside and are_held(requirement=requirement, row=row)]


def _halfway_rows(*, requirement: Requirement, step: Step, place: int | None) -> list[Row]:
    """The values that show how a column is rounded, beside a number that changes none of them."""
    if place is None or not isinstance(step.result, FloatType):
        return []
    kind: NumberType = tuple(requirement.columns.values())[place]
    if isinstance(kind, (FloatType, ListType)) or isinstance(step.operands[0], Step):
        return []
    exact: DecimalType = (
        kind if isinstance(kind, DecimalType) else DecimalType(len(str(whole_limits(kind)[1])), 0)
    )
    values: list[str] = [
        decimal_text(steps=-steps if number % 2 else steps, kind=exact)
        for number, steps in enumerate(
            halfway_steps(digits=exact.precision, decimals=exact.scale, kind=step.result)
        )
    ]
    rows: list[Row] = [(value,) for value in values]
    if len(requirement.columns) > 1:
        operators: set[str] = {
            FLOAT_OPERATIONS.get(one.operation, "") for one in steps_of(requirement.asks)
        }
        beside: str = "1" if operators & {MULTIPLY, QUOTIENT} else "0"
        for one in steps_of(requirement.asks):
            if one.operation in FLOAT_EXTREMES:
                other: NumberType = tuple(requirement.columns.values())[1 - place]
                beside = _losing_end(kind=other, is_greatest=one.operation == GREATEST_FLOAT)
            if one.operation == FLOAT_REMAINDER:
                beside = BESIDE_REMAINDER
        rows = [(value, beside) if place == 0 else (beside, value) for value in values]
    return [row for row in rows if are_held(requirement=requirement, row=row)]


def _losing_end(*, kind: NumberType, is_greatest: bool) -> str:
    """The end of the other column's type that is never the greatest, or never the least."""
    if isinstance(kind, WholeType):
        return str(whole_limits(kind)[0 if is_greatest else 1])
    if isinstance(kind, DecimalType):
        steps: int = largest_steps(kind)
        return decimal_text(steps=-steps if is_greatest else steps, kind=kind)
    return "-inf" if is_greatest else "inf"


def rows_between_columns(*, requirement: Requirement, step: Step) -> list[Row]:
    """The rows of an add, a subtract or a multiply of the two columns."""
    left, right = (_given(operand=one, requirement=requirement) for one in step.operands)
    texts: list[tuple[str, str]] = _texts(step=step, left=left, right=right)
    first_is_left: bool = next(iter(requirement.columns)) == column_of(
        operand=step.operands[0], requirement=requirement
    )
    rows: list[Row] = [(one, other) if first_is_left else (other, one) for one, other in texts]
    return [row for row in rows if are_held(requirement=requirement, row=row)]


def _given(*, operand: Operand, requirement: Requirement) -> AnswerType | None:
    """An operand's type, or its column's where that is cast to a longer decimal."""
    if not isinstance(operand, Step) or operand.operation != CAST_DECIMAL:
        return kind_of(operand=operand, requirement=requirement)
    kind: AnswerType | None = _given(operand=operand.operands[0], requirement=requirement)
    if not isinstance(kind, WholeType):
        return kind
    return DecimalType(len(str(whole_limits(kind)[1])), 0)


def rows_behind_a_sign(*, requirement: Requirement, step: Step) -> list[Row]:
    """The rows whose sum or product no storage can hold with the other sign."""
    names: list[str] = list(requirement.columns)
    (operand,) = step.operands
    if not isinstance(operand, Step) or operand.operation not in (ADD, SUBTRACT, MULTIPLY):
        return []
    sides: list[str | None] = [
        column_of(operand=one, requirement=requirement) for one in operand.operands
    ]
    left, right, result = _decimals(
        *(kind_of(operand=one, requirement=requirement) for one in operand.operands), operand.result
    )
    if sorted(map(str, sides)) != names or left is None or right is None or result is None:
        return []
    texts: list[tuple[str, str]] = [
        (decimal_text(steps=one, kind=left), decimal_text(steps=other, kind=right))
        for one, other in storage_edges(
            operator=operand.operation, left=left, right=right, result=result
        )
    ]
    rows: list[Row] = [(one, other) if sides == names else (other, one) for one, other in texts]
    return [row for row in rows if are_held(requirement=requirement, row=row)]


def rows_beside_a_constant(*, requirement: Requirement, step: Step) -> list[Row]:
    """The column's values that matter beside the number written in the expression."""
    (name,) = requirement.columns
    sides: list[str | None] = [
        column_of(operand=one, requirement=requirement) for one in step.operands
    ]
    others: list[str] = [one for one in step.operands if isinstance(one, str) and one != name]
    if name not in sides or not others:
        return []
    left, right = (_given(operand=one, requirement=requirement) for one in step.operands)
    place: int = sides.index(name)
    constant: Decimal = Decimal(others[0])
    texts: list[tuple[str, str]] = _texts(
        step=step,
        left=left,
        right=right,
        written=(constant, None) if place else (None, constant),
    )
    rows: list[Row] = [(pair[place],) for pair in texts]
    return [row for row in rows if are_held(requirement=requirement, row=row)]


def width_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Numbers on both sides of each width, and every other bit or every exponent near a power."""
    name: str | None = column_of(operand=step.operands[0], requirement=requirement)
    if name is None or len(requirement.columns) > 1:
        return []
    kind: NumberType = requirement.columns[name]
    if not isinstance(kind, WholeType):
        return []
    edges: set[int] = {1 << bits for bits in (7, 8, 15, 16, 31, 32, 63, 64)}
    alternate: int = ((1 << kind.bits) - 1) // 3
    more: set[int] = {alternate, 2 * alternate, ~alternate}
    if step.operation == WHOLE_POWER:
        more = set(range(-3, 68))
    else:
        edges.add(1 << step.settings[COUNTED])
    sizes: set[int] = {edge + near for edge, near in product(edges, (-1, 0, 1))}
    numbers: set[int] = {*sizes, *(-size for size in sizes), *more}
    return [(str(number),) for number in sorted(numbers) if holds(kind=kind, number=number)]


def divide_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """The rows of a divide of the two columns, which may be inside another."""
    dividend, divisor = (
        _digits_of(operand=operand, requirement=requirement) for operand in step.operands
    )
    (result,) = _decimals(step.result)
    if dividend is None or divisor is None:
        raise UnsupportedColumnsError(requirement.sql)
    cases: tuple[DivideCase, ...] = divide_cases(dividend=dividend, divisor=divisor, result=result)
    elsewhere: DecimalType | None = kept_elsewhere(requirement)
    if elsewhere:
        cases += divide_cases(dividend=dividend, divisor=divisor, result=elsewhere)
    nested: NestedDivide | None = _nested(requirement)
    if nested:
        cases += inner_rounding_cases(nested)
    dividend_first: bool = next(iter(requirement.columns)) == column_of(
        operand=step.operands[0], requirement=requirement
    )
    rows: list[Row] = [
        (case.dividend, case.divisor) if dividend_first else (case.divisor, case.dividend)
        for case in cases
    ]
    return [row for row in rows if are_held(requirement=requirement, row=row)]


def _digits_of(*, operand: Operand, requirement: Requirement) -> DecimalType | None:
    """A column's type, or the digits a whole number needs, whatever decimal it is turned into."""
    name: str | None = column_of(operand=operand, requirement=requirement)
    kind: NumberType | None = requirement.columns[name] if name else None
    if isinstance(kind, WholeType):
        return DecimalType(len(str(whole_limits(kind)[1])), 0)
    return kind if isinstance(kind, DecimalType) else None


def nearest_values(*, requirement: Requirement, step: Step) -> list[str]:
    """For a column over a constant, the values whose answers come closest to a rounding point."""
    left, right = step.operands
    if column_of(operand=left, requirement=requirement) is None:
        return []
    kind: DecimalType | None = _digits_of(operand=left, requirement=requirement)
    constant, kept = _decimals(
        requirement.constant_type,
        step.result or kept_elsewhere(requirement),
    )
    if kind is None or constant is None or kept is None:
        raise UnsupportedColumnsError(requirement.sql)
    pairs: tuple[RoundingPair, ...] = nearest_to(
        dividend=kind,
        divisor_steps=abs(int(Decimal(str(right)).scaleb(constant.scale))),
        shift=kept.scale + constant.scale - kind.scale,
    )
    values: list[str] = []
    for pair in pairs:
        values += [decimal_text(steps=sign * pair.dividend, kind=kind) for sign in (1, -1)]
    return [value for value in values if are_held(requirement=requirement, row=(value,))]


def _nested(requirement: Requirement) -> NestedDivide | None:
    """The divide inside another, unless its values decide its decimals."""
    steps: tuple[Step, ...] = steps_of(requirement.asks)
    if len(steps) == 1 or any(step.operation != DIVIDE for step in steps):
        return None
    outer, inner = steps
    dividend, divisor, first, last = _decimals(
        *(requirement.columns[str(operand)] for operand in inner.operands),
        inner.result,
        outer.result,
    )
    if dividend is None or divisor is None or first is None or last is None:
        return None
    left, right = outer.operands
    inner_is_dividend: bool = isinstance(left, Step)
    other: Operand = right if inner_is_dividend else left
    return NestedDivide(
        dividend=dividend,
        divisor=divisor,
        inner_decimals=first.scale,
        inner_is_dividend=inner_is_dividend,
        other_is_dividend=other == inner.operands[0],
        decimals=last.scale,
        rounding=outer.settings[ROUNDING],
    )


def _texts(
    *,
    step: Step,
    left: AnswerType | None,
    right: AnswerType | None,
    written: tuple[Decimal | None, Decimal | None] = (None, None),
) -> list[tuple[str, str]]:
    """The pairs of an operation's two sides, one of which the expression may have written."""
    if isinstance(step.result, WholeType):
        if not isinstance(left, WholeType) or not isinstance(right, WholeType):
            raise UnsupportedColumnsError(step.operation)
        first_side, second_side = (None if one is None else int(one) for one in written)
        found: tuple[tuple[int, int], ...] = whole_pairs(
            operator=WHOLE_OPERATIONS[step.operation],
            left=left,
            right=right,
            result=step.result,
            written=(first_side, second_side),
        )
        return [(str(one), str(other)) for one, other in found]
    if written[0] is not None:
        turned: list[tuple[str, str]] = _texts(
            step=step, left=right, right=left, written=(None, written[0])
        )
        return [(one, other) for other, one in turned]
    first, second, result = _decimals(left, right, step.result)
    if first is None or second is None or result is None:
        raise UnsupportedColumnsError(step.operation)
    steps: tuple[int, ...] = (
        () if written[1] is None else (abs(int(written[1].scaleb(second.scale))),)
    )
    pairs: tuple[tuple[int, int], ...] = (
        product_pairs(left=first, right=second, result=result, rights=steps)
        if step.operation == MULTIPLY
        else sum_pairs(left=first, right=second, result=result, rights=steps)
    )
    return [
        (decimal_text(steps=one, kind=first), decimal_text(steps=other, kind=second))
        for one, other in pairs
    ]


def _decimals(*kinds: AnswerType | None) -> list[DecimalType | None]:
    return [kind if isinstance(kind, DecimalType) else None for kind in kinds]


def are_held(*, requirement: Requirement, row: Row) -> bool:
    """Whether each column's type has the value given for it. Decimals are given their own."""
    return all(
        _is_held(kind=kind, value=value)
        for kind, value in zip(requirement.columns.values(), row, strict=True)
        if value is not None
    )


def _is_held(*, kind: NumberType, value: str) -> bool:
    if isinstance(kind, ListType):
        return True
    if isinstance(kind, FloatType):
        return is_same_float(left=float(value), right=float_of(text=value, kind=kind))
    if isinstance(kind, DecimalType):
        return abs(Fraction(value)) < 10 ** (kind.precision - kind.scale)
    return holds(kind=kind, number=int(value))


def held_rows(
    *, rows: tuple[tuple[str | None, str | None], ...], kinds: tuple[NumberType, NumberType]
) -> list[Row]:
    """The rows that both columns hold exactly, each number written as its column's type does."""
    first, second = kinds
    return [
        row
        for left, right in rows
        if len(row := (*_held(value=left, kind=first), *_held(value=right, kind=second)))
        == len(kinds)
    ]


def _held(*, value: str | None, kind: NumberType) -> tuple[str | None, ...]:
    """The number as this type writes it, and nothing where the type does not hold it."""
    if value is None or isinstance(kind, FloatType):
        return (value,)
    number: float = float(value)
    if not math.isfinite(number) or (not number and value.startswith("-")):
        return ()
    steps: Fraction = Fraction(value) * (10**kind.scale if isinstance(kind, DecimalType) else 1)
    if steps.denominator != 1:
        return ()
    if isinstance(kind, DecimalType):
        return (decimal_text(steps=int(steps), kind=kind),)
    return (str(int(steps)),)


def cut_pairs(
    *, dividend: NumberType, divisor: NumberType, written: Decimal | None, result: AnswerType | None
) -> list[tuple[str, str]]:
    """Multiples of the divisor and one last digit either side, in every pair of signs that fits."""
    steps: int | None = None if written is None else abs(int(written.scaleb(_scale(divisor))))
    found: list[tuple[str, str]] = []
    for left, right in _above_zero(
        dividend=dividend,
        divisor=divisor,
        written=steps,
        most=_largest(result) // 10 ** _scale(result) if result else None,
    ):
        for one, other in product((left, -left), (right, -right)):
            pair: tuple[str, str] = (
                _text(steps=one, kind=dividend),
                _text(steps=other, kind=divisor),
            )
            if _is_held(kind=dividend, value=pair[0]) and _is_held(kind=divisor, value=pair[1]):
                found.append(pair)
    return found


def _above_zero(
    *, dividend: NumberType, divisor: NumberType, written: int | None, most: int | None
) -> list[tuple[int, int]]:
    """In steps of last decimals. `most` is the largest whole answer the type holds."""
    finer: int = 10 ** max(_scale(divisor) - _scale(dividend), 0)
    coarser: int = 10 ** max(_scale(dividend) - _scale(divisor), 0)
    largest: int = _largest(divisor) // finer
    sizes: tuple[int, ...] = (3, 10 ** (len(str(largest)) // 2), largest)
    found: list[tuple[int, int]] = []
    for steps in (written,) if written is not None else (size * finer for size in sizes):
        unit, rest = divmod(steps * coarser, finer)
        if not unit or rest:
            continue
        fits: int = _largest(dividend) // unit
        ends: tuple[int, ...] = () if most is None else (most, most + 1)
        for times in {one for one in (1, fits, *ends) if 0 < one <= fits}:
            found += [(times * unit + more, steps) for more in (-1, 0, 1)]
    if most is not None:
        smallest: int = written or 1
        for limit in {most + 1, int(BIGINT_LIMIT)}:
            past: int = -(-limit * smallest * coarser // finer)
            found += [(past + more, smallest) for more in (-1, 0, 1)]
    return found


def _scale(kind: AnswerType) -> int:
    return kind.scale if isinstance(kind, DecimalType) else 0


def _largest(kind: AnswerType | None) -> int:
    """In steps of last decimals."""
    if isinstance(kind, WholeType):
        return whole_limits(kind)[1]
    return largest_steps(kind) if isinstance(kind, DecimalType) else 0


def _text(*, steps: int, kind: NumberType) -> str:
    return decimal_text(steps=steps, kind=kind) if isinstance(kind, DecimalType) else str(steps)

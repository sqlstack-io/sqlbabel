"""The input rows one operation must be answered on."""

from __future__ import annotations

from decimal import Decimal

from scripts.form_progress._helpers.meaning import kept_elsewhere
from scripts.form_progress._helpers.steps import column_of, kind_of, steps_of
from scripts.form_progress.constants import (
    AS_DECIMAL,
    DIVIDE,
    MULTIPLY,
    ROUNDING,
    WHOLE_OPERATIONS,
)
from scripts.form_progress.exceptions import UnsupportedColumnsError
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand, Row
from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements._helpers.nearest import nearest_to
from scripts.form_requirements._helpers.wholes import holds
from scripts.form_requirements.main.decimal_extremes import decimal_extremes
from scripts.form_requirements.main.divide_cases import divide_cases
from scripts.form_requirements.main.inner_rounding_cases import inner_rounding_cases
from scripts.form_requirements.main.product_pairs import product_pairs
from scripts.form_requirements.main.sum_pairs import sum_pairs
from scripts.form_requirements.main.whole_extremes import whole_extremes
from scripts.form_requirements.main.whole_pairs import whole_pairs
from scripts.form_requirements.models import (
    DecimalType,
    DivideCase,
    NestedDivide,
    RoundingPair,
    WholeType,
)
from scripts.form_requirements.types import NumberType


def extreme_values(*, requirement: Requirement, name: str) -> tuple[str | None, ...]:
    """The values one column must be tested on whatever it is used for."""
    kind: NumberType = requirement.columns[name]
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


def rows_between_columns(*, requirement: Requirement, step: Step) -> list[Row]:
    """The rows of an add, a subtract or a multiply of the two columns."""
    left, right = (kind_of(operand=one, requirement=requirement) for one in step.operands)
    texts: list[tuple[str, str]] = _texts(step=step, left=left, right=right)
    first_is_left: bool = next(iter(requirement.columns)) == column_of(
        operand=step.operands[0], requirement=requirement
    )
    rows: list[Row] = [(one, other) if first_is_left else (other, one) for one, other in texts]
    return [row for row in rows if _are_held(requirement=requirement, row=row)]


def rows_beside_a_constant(*, requirement: Requirement, step: Step) -> list[Row]:
    """The column's values that matter beside the number written in the expression."""
    (name,) = requirement.columns
    sides: list[str | None] = [
        column_of(operand=one, requirement=requirement) for one in step.operands
    ]
    others: list[str] = [one for one in step.operands if isinstance(one, str) and one != name]
    if name not in sides or not others:
        return []
    left, right = (kind_of(operand=one, requirement=requirement) for one in step.operands)
    place: int = sides.index(name)
    constant: Decimal = Decimal(others[0])
    texts: list[tuple[str, str]] = _texts(
        step=step,
        left=left,
        right=right,
        written=(constant, None) if place else (None, constant),
    )
    rows: list[Row] = [(pair[place],) for pair in texts]
    return [row for row in rows if _are_held(requirement=requirement, row=row)]


def divide_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """The rows of a divide of the two columns, which may be inside another."""
    left, right = (str(operand) for operand in step.operands)
    dividend, divisor, result = _decimals(
        requirement.columns[left], requirement.columns[right], step.result
    )
    if dividend is None or divisor is None:
        raise UnsupportedColumnsError(requirement.sql)
    cases: tuple[DivideCase, ...] = divide_cases(dividend=dividend, divisor=divisor, result=result)
    elsewhere: DecimalType | None = kept_elsewhere(requirement)
    if elsewhere:
        cases += divide_cases(dividend=dividend, divisor=divisor, result=elsewhere)
    nested: NestedDivide | None = _nested(requirement)
    if nested:
        cases += inner_rounding_cases(nested)
    dividend_first: bool = next(iter(requirement.columns)) == left
    return [
        (case.dividend, case.divisor) if dividend_first else (case.divisor, case.dividend)
        for case in cases
    ]


def nearest_values(*, requirement: Requirement, step: Step) -> list[str]:
    """For a column over a constant, the values whose answers come closest to a rounding point."""
    left, right = step.operands
    if left not in requirement.columns:
        return []
    kind, constant, kept = _decimals(
        requirement.columns[str(left)],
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
    return values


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
    left: NumberType | None,
    right: NumberType | None,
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


def _decimals(*kinds: NumberType | None) -> list[DecimalType | None]:
    return [kind if isinstance(kind, DecimalType) else None for kind in kinds]


def _are_held(*, requirement: Requirement, row: Row) -> bool:
    """Whether each whole-number column's type has the value given for it."""
    return all(
        holds(kind=kind, number=int(value))
        for kind, value in zip(requirement.columns.values(), row, strict=True)
        if isinstance(kind, WholeType) and value is not None
    )

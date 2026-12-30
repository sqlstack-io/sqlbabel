"""The input rows one operation must be answered on."""

from __future__ import annotations

from decimal import Decimal

from scripts.form_progress._helpers.meaning import kept_elsewhere
from scripts.form_progress._helpers.steps import kind_of, steps_of
from scripts.form_progress.constants import DIVIDE, MULTIPLY, ROUNDING
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand, Row
from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements._helpers.nearest import nearest_to
from scripts.form_requirements.main.divide_cases import divide_cases
from scripts.form_requirements.main.inner_rounding_cases import inner_rounding_cases
from scripts.form_requirements.main.product_pairs import product_pairs
from scripts.form_requirements.main.sum_pairs import sum_pairs
from scripts.form_requirements.models import DecimalType, DivideCase, NestedDivide, RoundingPair


def rows_between_columns(*, requirement: Requirement, step: Step) -> list[Row]:
    """The rows of an add, a subtract or a multiply of the two columns."""
    left, right = (kind_of(operand=one, requirement=requirement) for one in step.operands)
    if left is None or right is None or step.result is None:
        return []
    pairs: tuple[tuple[int, int], ...] = (
        product_pairs(left=left, right=right, result=step.result)
        if step.operation == MULTIPLY
        else sum_pairs(left=left, right=right, result=step.result)
    )
    texts: list[tuple[str, str]] = [
        (decimal_text(steps=one, kind=left), decimal_text(steps=other, kind=right))
        for one, other in pairs
    ]
    first_is_left: bool = next(iter(requirement.columns)) == step.operands[0]
    return [(one, other) if first_is_left else (other, one) for one, other in texts]


def rows_beside_a_constant(*, requirement: Requirement, step: Step) -> list[Row]:
    """The column's values that matter beside the number written in the expression."""
    (name,) = requirement.columns
    constant: DecimalType | None = requirement.constant_type
    others: list[str] = [one for one in step.operands if isinstance(one, str) and one != name]
    if name not in step.operands or not others or constant is None or step.result is None:
        return []
    kind: DecimalType = requirement.columns[name]
    steps: tuple[int, ...] = (abs(int(Decimal(others[0]).scaleb(constant.scale))),)
    pairs: tuple[tuple[int, int], ...] = (
        product_pairs(left=kind, right=constant, result=step.result, rights=steps)
        if step.operation == MULTIPLY
        else sum_pairs(left=kind, right=constant, result=step.result, rights=steps)
    )
    return [(decimal_text(steps=one, kind=kind),) for one, _ in pairs]


def divide_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """The rows of a divide of the two columns, which may be inside another."""
    left, right = (str(operand) for operand in step.operands)
    cases: tuple[DivideCase, ...] = divide_cases(
        dividend=requirement.columns[left], divisor=requirement.columns[right], result=step.result
    )
    elsewhere: DecimalType | None = kept_elsewhere(requirement)
    if elsewhere:
        cases += divide_cases(
            dividend=requirement.columns[left],
            divisor=requirement.columns[right],
            result=elsewhere,
        )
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
    constant: DecimalType | None = requirement.constant_type
    kept: DecimalType | None = step.result or kept_elsewhere(requirement)
    if left not in requirement.columns or constant is None or kept is None:
        return []
    kind: DecimalType = requirement.columns[str(left)]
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
    if inner.result is None or outer.result is None:
        return None
    left, right = outer.operands
    inner_is_dividend: bool = isinstance(left, Step)
    other: Operand = right if inner_is_dividend else left
    return NestedDivide(
        dividend=requirement.columns[str(inner.operands[0])],
        divisor=requirement.columns[str(inner.operands[1])],
        inner_decimals=inner.result.scale,
        inner_is_dividend=inner_is_dividend,
        other_is_dividend=other == inner.operands[0],
        decimals=outer.result.scale,
        rounding=outer.settings[ROUNDING],
    )

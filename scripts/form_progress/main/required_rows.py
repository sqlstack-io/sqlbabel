"""The input rows a requirement must be answered on."""

from __future__ import annotations

from decimal import Decimal

from scripts.form_progress._helpers.meaning import kept_elsewhere
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements._helpers.nearest import nearest_to
from scripts.form_requirements.main.divide_cases import divide_cases
from scripts.form_requirements.main.inner_rounding_cases import inner_rounding_cases
from scripts.form_requirements.main.near_zero_values import near_zero_values
from scripts.form_requirements.models import (
    DecimalType,
    DivideCase,
    NestedDivide,
    RoundingPair,
)


def required_rows(requirement: Requirement) -> tuple[Row, ...]:
    """One value for each column, in the columns' order. Nobody writes these down by hand."""
    if len(requirement.columns) == 1:
        (kind,) = requirement.columns.values()
        values: tuple[str | None, ...] = (*near_zero_values(kind), *_nearest(requirement))
        return tuple((value,) for value in dict.fromkeys(values))
    left, right = requirement.operands
    kept: DecimalType | None = requirement.result
    if isinstance(left, tuple):
        (left, right), kept = left, requirement.inner
    elif isinstance(right, tuple):
        (left, right), kept = right, requirement.inner
    cases: tuple[DivideCase, ...] = divide_cases(
        dividend=requirement.columns[left],
        divisor=requirement.columns[str(right)],
        result=kept,
    )
    elsewhere: DecimalType | None = kept_elsewhere(requirement)
    if elsewhere:
        cases += divide_cases(
            dividend=requirement.columns[left],
            divisor=requirement.columns[str(right)],
            result=elsewhere,
        )
    nested: NestedDivide | None = _nested(requirement)
    if nested:
        cases += inner_rounding_cases(nested)
    dividend_first: bool = next(iter(requirement.columns)) == left
    rows: list[Row] = [
        (case.dividend, case.divisor) if dividend_first else (case.divisor, case.dividend)
        for case in cases
    ]
    return tuple(dict.fromkeys(rows))


def _nearest(requirement: Requirement) -> list[str]:
    """For a column over a constant, the values whose answers come closest to a rounding point."""
    left, right = requirement.operands
    constant: DecimalType | None = requirement.constant_type
    kept: DecimalType | None = requirement.result or kept_elsewhere(requirement)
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
    left, right = requirement.operands
    if isinstance(left, tuple):
        inner, other = left, right
    elif isinstance(right, tuple):
        inner, other = right, left
    else:
        return None
    if requirement.inner is None or requirement.result is None:
        return None
    return NestedDivide(
        dividend=requirement.columns[inner[0]],
        divisor=requirement.columns[inner[1]],
        inner_decimals=requirement.inner.scale,
        inner_is_dividend=isinstance(left, tuple),
        other_is_dividend=other == inner[0],
        decimals=requirement.result.scale,
        rounding=requirement.rounding,
    )

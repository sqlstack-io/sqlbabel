"""The tree a requirement expects, beside the one its reader makes."""

from __future__ import annotations

import math
from decimal import Decimal
from fractions import Fraction
from typing import Any

from scripts.form_progress._helpers.steps import constant_of, kind_of, shape_of
from scripts.form_progress.constants import (
    ABSOLUTE,
    ABSOLUTE_FLOAT,
    ABSOLUTE_WHOLE,
    ANY_OTHER,
    AS_DECIMAL,
    AS_FLOAT,
    BIGQUERY,
    BOUNDS,
    BUCKET,
    BUCKET_FLOAT,
    BY_VALUE,
    CAST_FLOAT,
    CASTS,
    COUNT_BITS,
    DECIMAL_POWER,
    DECIMAL_ROOT,
    DIVIDES,
    DIVISOR_EXPONENT,
    DOUBLE,
    ENDS,
    EXACT_RULE,
    FLOAT_CHECKS,
    FLOAT_EXTREMES,
    FLOAT_OPERATIONS,
    FLOAT_REMAINDER,
    HIDES,
    INTEGER,
    LIST_ANSWERS,
    MATHS_LIMITS,
    MAY_HIDE,
    MAY_LOSE_SIGN,
    NEGATE,
    NEGATE_FLOAT,
    NEGATE_WHOLE,
    OPERANDS,
    POWER,
    REPLACE_FLOAT,
    REPLACE_WHOLE,
    ROUND,
    ROUND_DECIMALS,
    ROUND_FLOAT,
    ROUND_QUOTIENT,
    ROUND_TENS,
    ROUND_TO_BIGINT,
    ROUND_WHOLE,
    RULE,
    SEEDED,
    SIGN,
    SIGN_FLOAT,
    SQUARE_ROOT,
    TRUTH_AS_NUMBER,
    UNSCALED,
    WHOLE_DIGITS,
    WHOLE_POWER,
)
from scripts.form_progress.main.roundings.bigint_ends import bigint_ends
from scripts.form_progress.main.zeros.zero_sign_names import zero_sign_names
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand
from scripts.form_requirements._helpers.floats import float_of
from scripts.form_requirements.models import FloatType


def is_expected(*, tree: dict[str, Any], requirement: Requirement) -> bool:
    """Whether `tree` is what is required, with each input on its own side."""
    if requirement.warehouse == BIGQUERY and zero_sign_names(
        requirement=requirement, target=ANY_OTHER
    ):
        inside: list[dict[str, Any]] = tree.get(OPERANDS, [])
        if len(inside) != 1 or tree != {"operation": MAY_LOSE_SIGN, OPERANDS: inside}:
            return False
        (tree,) = inside
    return _is_operand(node=tree, operand=requirement.asks, requirement=requirement)


def _is_operand(*, node: dict[str, Any], operand: Operand, requirement: Requirement) -> bool:
    if isinstance(operand, Step):
        if operand.hides:
            if len(node.get(OPERANDS, [])) != 1:
                return False
            (inside,) = node[OPERANDS]
            marked: dict[str, Any] = {"operation": MAY_HIDE, HIDES: operand.hides}
            if node != {**marked, OPERANDS: [inside]}:
                return False
            node = inside
        return _is_step(node=node, step=operand, requirement=requirement)
    if operand in requirement.columns:
        return node == {"column": operand}
    if DOUBLE in node or isinstance(requirement.constant_type, FloatType):
        written: bool = isinstance(requirement.constant_type, FloatType)
        return written and DOUBLE in node and float(node[DOUBLE]) == float(operand)
    if INTEGER in node:
        return Decimal(node[INTEGER]) == Decimal(operand)
    if UNSCALED in node:
        return Decimal(node[UNSCALED]).scaleb(-node["scale"]) == Decimal(operand)
    return False


def _is_step(*, node: dict[str, Any], step: Step, requirement: Requirement) -> bool:
    found: list[dict[str, Any]] = node.get(OPERANDS, [])
    expected: dict[str, Any] = {
        "operation": step.operation,
        **_types(step=step, requirement=requirement),
        **step.settings,
    }
    if step.operation == FLOAT_REMAINDER:
        expected[DIVISOR_EXPONENT] = _exponent_of(step=step, requirement=requirement)
    if step.operation == ROUND_TO_BIGINT:
        expected[ENDS] = bigint_ends(step=step, requirement=requirement)
    return (
        {key: value for key, value in node.items() if key != OPERANDS} == expected
        and len(found) == len(step.operands)
        and all(
            _is_operand(node=one, operand=operand, requirement=requirement)
            for one, operand in zip(found, step.operands, strict=True)
        )
    )


def _types(*, step: Step, requirement: Requirement) -> dict[str, Any]:
    kinds: list[list[int] | str | None] = [
        shape_of(kind) if (kind := kind_of(operand=operand, requirement=requirement)) else None
        for operand in step.operands
    ]
    if step.operation == SEEDED:
        return {}
    result: list[int] | str = shape_of(step.result) if step.result else BY_VALUE
    if step.operation in (
        *FLOAT_OPERATIONS,
        *FLOAT_EXTREMES,
        FLOAT_REMAINDER,
        ROUND_DECIMALS,
        ROUND_FLOAT,
        ROUND_QUOTIENT,
        ROUND_TENS,
        ROUND_TO_BIGINT,
        SQUARE_ROOT,
        POWER,
        *LIST_ANSWERS,
        *MATHS_LIMITS,
        REPLACE_FLOAT,
        TRUTH_AS_NUMBER,
        CAST_FLOAT,
    ):
        return {"result": result}
    if step.operation in (
        NEGATE,
        NEGATE_FLOAT,
        ABSOLUTE_FLOAT,
        DECIMAL_POWER,
        DECIMAL_ROOT,
        WHOLE_DIGITS,
        *FLOAT_CHECKS,
    ):
        return {"value": kinds[0]}
    if step.operation in (
        *CASTS,
        NEGATE_WHOLE,
        AS_DECIMAL,
        AS_FLOAT,
        ROUND,
        ROUND_WHOLE,
        ABSOLUTE,
        ABSOLUTE_WHOLE,
        BUCKET_FLOAT,
        COUNT_BITS,
        REPLACE_WHOLE,
        WHOLE_POWER,
        SIGN,
        SIGN_FLOAT,
    ):
        return {"value": kinds[0], "result": result}
    if step.operation == BUCKET:
        return {"value": kinds[0], BOUNDS: _every_bound(step.operands[1:]), "result": result}
    names: tuple[str, str] = (
        ("dividend", "divisor") if step.operation in DIVIDES else ("left", "right")
    )
    return dict(zip(names, kinds, strict=True)) | {"result": result}


def _exponent_of(*, step: Step, requirement: Requirement) -> int | None:
    """What an exact remainder must say: the k of a written divisor whose size is 2 to the k."""
    written: str | None = constant_of(step.operands[1])
    if written is None or written in requirement.columns or not isinstance(step.result, FloatType):
        return None
    if step.settings[RULE] != EXACT_RULE:
        return None
    number: float = float_of(text=written, kind=step.result)
    digits, power = math.frexp(abs(number))
    return power - 1 if digits == float(Fraction(1, 2)) else None


def _every_bound(bounds: tuple[Operand, ...]) -> list[int]:
    """The fewest digits, and decimals, that hold every bound."""
    numbers: list[Decimal] = [Decimal(str(bound)) for bound in bounds]
    decimals: int = max(-int(number.as_tuple().exponent) for number in numbers)
    whole: int = max(number.adjusted() + 1 if number else 1 for number in numbers)
    return [max(whole, 0) + decimals, decimals]

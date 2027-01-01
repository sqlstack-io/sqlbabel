"""The tree a requirement expects, beside the one its reader makes."""

from __future__ import annotations

from decimal import Decimal
from typing import Any

from scripts.form_progress._helpers.steps import kind_of, shape_of
from scripts.form_progress.constants import (
    ABSOLUTE,
    ABSOLUTE_FLOAT,
    ABSOLUTE_WHOLE,
    AS_DECIMAL,
    AS_FLOAT,
    BOUNDS,
    BUCKET,
    BUCKET_FLOAT,
    BY_VALUE,
    CASTS,
    COUNT_BITS,
    DIVIDES,
    DOUBLE,
    FLOAT_CHECKS,
    FLOAT_EXTREMES,
    FLOAT_OPERATIONS,
    HIDES,
    INTEGER,
    LIST_ANSWERS,
    MATHS_LIMITS,
    MAY_HIDE,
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
    ROUND_WHOLE,
    SEEDED,
    SIGN,
    SIGN_FLOAT,
    SQUARE_ROOT,
    TRUTH_AS_NUMBER,
    UNSCALED,
    WHOLE_DIGITS,
)
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand
from scripts.form_requirements.models import FloatType


def is_expected(*, tree: dict[str, Any], requirement: Requirement) -> bool:
    """Whether `tree` is what is required, with each input on its own side."""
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
        ROUND_DECIMALS,
        ROUND_FLOAT,
        SQUARE_ROOT,
        POWER,
        *LIST_ANSWERS,
        *MATHS_LIMITS,
        REPLACE_FLOAT,
        TRUTH_AS_NUMBER,
    ):
        return {"result": result}
    if step.operation in (NEGATE, NEGATE_FLOAT, ABSOLUTE_FLOAT, WHOLE_DIGITS, *FLOAT_CHECKS):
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


def _every_bound(bounds: tuple[Operand, ...]) -> list[int]:
    """The fewest digits, and decimals, that hold every bound."""
    numbers: list[Decimal] = [Decimal(str(bound)) for bound in bounds]
    decimals: int = max(-int(number.as_tuple().exponent) for number in numbers)
    whole: int = max(number.adjusted() + 1 if number else 1 for number in numbers)
    return [max(whole, 0) + decimals, decimals]

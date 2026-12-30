"""The tree a requirement expects, beside the one its reader makes."""

from __future__ import annotations

from decimal import Decimal
from typing import Any

from scripts.form_progress.constants import BY_VALUE, INTEGER, OPERANDS, UNSCALED
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Operand
from scripts.form_requirements.models import DecimalType


def is_expected(*, tree: dict[str, Any], requirement: Requirement) -> bool:
    """Whether `tree` is the required operation, with each input on its own side."""
    return _is_divide(
        node=tree,
        operands=requirement.operands,
        result=requirement.result,
        requirement=requirement,
    )


def _is_divide(
    *,
    node: dict[str, Any],
    operands: tuple[Operand, Operand],
    result: DecimalType | None,
    requirement: Requirement,
) -> bool:
    left, right = operands
    expected: dict[str, Any] = {
        "operation": "exact divide",
        "dividend": _pair(_kind(operand=left, requirement=requirement)),
        "divisor": _pair(_kind(operand=right, requirement=requirement)),
        "result": _pair(result) if result else BY_VALUE,
        "rounding": requirement.rounding,
        "on_zero": requirement.on_zero,
    }
    found: list[dict[str, Any]] = node.get(OPERANDS, [])
    return (
        {key: value for key, value in node.items() if key != OPERANDS} == expected
        and len(found) == len(operands)
        and all(
            _is_operand(node=one, operand=operand, requirement=requirement)
            for one, operand in zip(found, operands, strict=True)
        )
    )


def _kind(*, operand: Operand, requirement: Requirement) -> DecimalType | None:
    if isinstance(operand, tuple):
        return requirement.inner
    return requirement.columns.get(operand, requirement.constant_type)


def _pair(kind: DecimalType | None) -> list[int] | None:
    return [kind.precision, kind.scale] if kind else None


def _is_operand(*, node: dict[str, Any], operand: Operand, requirement: Requirement) -> bool:
    if isinstance(operand, tuple):
        return _is_divide(
            node=node, operands=operand, result=requirement.inner, requirement=requirement
        )
    if operand in requirement.columns:
        return node == {"column": operand}
    if INTEGER in node:
        return Decimal(node[INTEGER]) == Decimal(operand)
    if UNSCALED in node:
        return Decimal(node[UNSCALED]).scaleb(-node["scale"]) == Decimal(operand)
    return False

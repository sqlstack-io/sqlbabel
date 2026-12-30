"""The tree a requirement expects, beside the one its reader makes."""

from __future__ import annotations

from decimal import Decimal
from typing import Any

from scripts.form_progress.constants import BY_VALUE, INTEGER, OPERANDS, UNSCALED
from scripts.form_progress.models import Requirement
from scripts.form_requirements.models import DecimalType


def is_expected(*, tree: dict[str, Any], requirement: Requirement) -> bool:
    """Whether `tree` is the required operation, with each input on its own side."""
    left, right = requirement.operands
    expected: dict[str, Any] = {
        "operation": "exact divide",
        "dividend": _pair(_kind(operand=left, requirement=requirement)),
        "divisor": _pair(_kind(operand=right, requirement=requirement)),
        "result": _pair(requirement.result) if requirement.result else BY_VALUE,
        "rounding": requirement.rounding,
        "on_zero": requirement.on_zero,
    }
    operands: list[dict[str, Any]] = tree.get(OPERANDS, [])
    return (
        {key: value for key, value in tree.items() if key != OPERANDS} == expected
        and len(operands) == len(requirement.operands)
        and all(
            _is_operand(node=node, operand=operand, requirement=requirement)
            for node, operand in zip(operands, requirement.operands, strict=True)
        )
    )


def _kind(*, operand: str, requirement: Requirement) -> DecimalType | None:
    return requirement.columns.get(operand, requirement.constant_type)


def _pair(kind: DecimalType | None) -> list[int] | None:
    return [kind.precision, kind.scale] if kind else None


def _is_operand(*, node: dict[str, Any], operand: str, requirement: Requirement) -> bool:
    if operand in requirement.columns:
        return node == {"column": operand}
    if INTEGER in node:
        return Decimal(node[INTEGER]) == Decimal(operand)
    if UNSCALED in node:
        return Decimal(node[UNSCALED]).scaleb(-node["scale"]) == Decimal(operand)
    return False

"""The tree a requirement expects, beside the one its reader makes."""

from __future__ import annotations

from decimal import Decimal
from typing import Any

from scripts.form_progress._helpers.steps import kind_of
from scripts.form_progress.constants import (
    AS_DECIMAL,
    BY_VALUE,
    DIVIDE,
    HIDES,
    INTEGER,
    MAY_HIDE,
    NEGATE,
    NEGATE_WHOLE,
    OPERANDS,
    UNSCALED,
)
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand
from scripts.form_requirements._helpers.wholes import whole_name
from scripts.form_requirements.models import WholeType
from scripts.form_requirements.types import NumberType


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
        _shape(kind_of(operand=operand, requirement=requirement)) for operand in step.operands
    ]
    if step.operation == NEGATE:
        return {"value": kinds[0]}
    if step.operation in (NEGATE_WHOLE, AS_DECIMAL):
        return {"value": kinds[0], "result": _shape(step.result)}
    names: tuple[str, str] = (
        ("dividend", "divisor") if step.operation == DIVIDE else ("left", "right")
    )
    return dict(zip(names, kinds, strict=True)) | {
        "result": _shape(step.result) if step.result else BY_VALUE
    }


def _shape(kind: NumberType | None) -> list[int] | str | None:
    if isinstance(kind, WholeType):
        return whole_name(kind)
    return [kind.precision, kind.scale] if kind else None

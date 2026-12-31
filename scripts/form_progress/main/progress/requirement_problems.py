"""What is wrong with one form's requirements before any answer is looked at."""

from __future__ import annotations

from pathlib import Path

from scripts.form_list.models import FormList
from scripts.form_progress._helpers.problems import feature_problems
from scripts.form_progress._helpers.read import read_left_out, read_not_covered
from scripts.form_progress._helpers.shown import show_requirements
from scripts.form_progress._helpers.steps import steps_of
from scripts.form_progress.constants import (
    MATHS_LIMITS,
    MAX_ULPS,
    MAX_ULPS_NEAR_ONE,
    POWER,
    POWER_LIMITS,
)
from scripts.form_progress.main.progress.left_out_problems import left_out_problems
from scripts.form_progress.models import LeftOutExample, NotCovered, Requirement


def requirement_problems(
    *,
    root: Path,
    program: Path,
    form_list: FormList,
    name: str,
    requirements: tuple[Requirement, ...],
) -> list[str]:
    """Features nobody covers, left-out SQL that is read, and powers off their measured limits."""
    not_covered: NotCovered = read_not_covered(root=root, name=name)
    examples: tuple[LeftOutExample, ...] = read_left_out(root=root, name=name)
    return [
        *feature_problems(
            form_list=form_list,
            name=name,
            requirements=requirements,
            left_out=not_covered.features,
        ),
        *left_out_problems(
            name=name,
            not_covered=not_covered,
            examples=examples,
            shown=show_requirements(program=program, requirements=examples),
        ),
        *_limit_problems(name=name, requirements=requirements),
    ]


def _limit_problems(*, name: str, requirements: tuple[Requirement, ...]) -> list[str]:
    """A requirement cannot allow more or fewer steps than were measured."""
    problems: list[str] = []
    for one in requirements:
        for step in steps_of(one.asks):
            stated: tuple[int | None, int | None] = (
                step.settings.get(MAX_ULPS),
                step.settings.get(MAX_ULPS_NEAR_ONE),
            )
            measured: tuple[int, int | None] | None = None
            if step.operation == POWER:
                measured = POWER_LIMITS[one.warehouse]
            elif step.operation in MATHS_LIMITS:
                measured = (MATHS_LIMITS[step.operation][one.warehouse], None)
            if measured is not None and stated != measured:
                problems.append(f"{name}: `{one.sql}` on {one.warehouse}: not the measured limits")
    return problems

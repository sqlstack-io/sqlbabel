"""What is wrong with one form's requirements before any answer is looked at."""

from __future__ import annotations

from pathlib import Path

from scripts.form_list.models import FormList
from scripts.form_progress._helpers.problems import feature_problems
from scripts.form_progress._helpers.read import read_left_out, read_not_covered
from scripts.form_progress._helpers.shown import show_requirements
from scripts.form_progress.main.left_out_problems import left_out_problems
from scripts.form_progress.models import LeftOutExample, NotCovered, Requirement


def requirement_problems(
    *,
    root: Path,
    program: Path,
    form_list: FormList,
    name: str,
    requirements: tuple[Requirement, ...],
) -> list[str]:
    """Features nobody covers or leaves out, and left-out SQL a reader does not refuse."""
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
    ]

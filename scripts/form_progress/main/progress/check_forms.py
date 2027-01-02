"""Every form, checked against its requirements and the real answers."""

from __future__ import annotations

from concurrent.futures import Future, ProcessPoolExecutor
from pathlib import Path

from scripts.form_list.models import FormList
from scripts.form_progress._helpers.read import read_answers
from scripts.form_progress._helpers.shown import show_requirements
from scripts.form_progress.constants import ANSWERS_DIRECTORY
from scripts.form_progress.main.progress.requirement_problems import requirement_problems
from scripts.form_progress.main.progress.work_out import work_out
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Progress, Requirement


def check_forms(
    *,
    root: Path,
    program: Path,
    form_list: FormList,
    requirements: dict[str, tuple[Requirement, ...]],
) -> dict[str, tuple[list[str], Progress]]:
    """The problems and progress of each form. The largest start first, one on every core."""
    with ProcessPoolExecutor() as pool:
        checks: dict[str, Future[tuple[list[str], Progress]]] = {
            name: pool.submit(
                _check_form,
                root=root,
                program=program,
                form_list=form_list,
                name=name,
                requirements=requirements[name],
            )
            for name in sorted(requirements, key=lambda name: -len(requirements[name]))
        }
    return {name: checks[name].result() for name in requirements}


def _check_form(
    *,
    root: Path,
    program: Path,
    form_list: FormList,
    name: str,
    requirements: tuple[Requirement, ...],
) -> tuple[list[str], Progress]:
    progress: Progress = work_out(
        requirements=requirements,
        asked=tuple(required_rows(requirement) for requirement in requirements),
        shown=show_requirements(program=program, requirements=requirements),
        answers=read_answers(directory=root / ANSWERS_DIRECTORY / name),
    )
    problems: list[str] = requirement_problems(
        root=root, program=program, form_list=form_list, name=name, requirements=requirements
    )
    return [*problems, *progress.problems], progress

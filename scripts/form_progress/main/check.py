"""Form progress entry point."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from scripts.form_list._helpers.read import read_form_list
from scripts.form_list.models import FormList
from scripts.form_progress._helpers.problems import feature_problems
from scripts.form_progress._helpers.read import (
    read_answers,
    read_left_out,
    read_not_covered,
    read_requirements,
)
from scripts.form_progress._helpers.shown import show_requirements
from scripts.form_progress._helpers.summary import progress_text
from scripts.form_progress.constants import ANSWERS_DIRECTORY, PROGRESS_FILE, SHOW_FORMS
from scripts.form_progress.main.left_out_problems import left_out_problems
from scripts.form_progress.main.required_rows import required_rows
from scripts.form_progress.main.work_out import work_out
from scripts.form_progress.models import LeftOutExample, NotCovered, Progress, Requirement
from scripts.hidden_cases.main.where_it_stands import where_it_stands


def run_form_progress(argv: list[str] | None = None) -> int:
    """Fail on a wrong tree or answer, an uncovered feature, or a progress file out of date."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path.cwd())
    parser.add_argument("--show-forms", type=Path, default=Path(SHOW_FORMS))
    parser.add_argument("--update", action="store_true")
    arguments: argparse.Namespace = parser.parse_args(argv)
    root: Path = arguments.root
    form_list: FormList = read_form_list(root=root)
    problems: list[str] = []
    progress: dict[str, Progress] = {}
    not_covered: dict[str, NotCovered] = {}
    for name, requirements in read_requirements(root=root).items():
        not_covered[name] = read_not_covered(root=root, name=name)
        problems += feature_problems(
            form_list=form_list,
            name=name,
            requirements=requirements,
            left_out=not_covered[name].features,
        )
        examples: tuple[LeftOutExample, ...] = read_left_out(root=root, name=name)
        problems += left_out_problems(
            name=name,
            not_covered=not_covered[name],
            examples=examples,
            shown=show_requirements(program=arguments.show_forms.resolve(), requirements=examples),
        )
        progress[name] = _progress(
            requirements=requirements,
            program=arguments.show_forms.resolve(),
            answers=root / ANSWERS_DIRECTORY / name,
        )
        problems += progress[name].problems
    text: str = progress_text(
        forms=len(form_list.forms), progress=progress, not_covered=not_covered
    )
    path: Path = root / PROGRESS_FILE
    if arguments.update:
        path.write_text(text, encoding="utf-8")
    elif not path.is_file() or path.read_text(encoding="utf-8") != text:
        problems.append(f"{PROGRESS_FILE} is out of date: run `make form-progress-update`")
    return _report(
        problems=problems,
        standings={name: where_it_stands(root=root, form=name) for name in progress},
    )


def _progress(*, requirements: tuple[Requirement, ...], program: Path, answers: Path) -> Progress:
    return work_out(
        requirements=requirements,
        asked=tuple(required_rows(requirement) for requirement in requirements),
        shown=show_requirements(program=program, requirements=requirements),
        answers=read_answers(directory=answers),
    )


def _report(*, problems: list[str], standings: dict[str, str]) -> int:
    lines: list[str] = [
        *problems,
        *(f"{name}: hidden cases {standing}" for name, standing in standings.items()),
        "FAILED" if problems else "passed",
    ]
    for line in lines:
        print(f"form progress: {line}", file=sys.stderr)
    return 1 if problems else 0

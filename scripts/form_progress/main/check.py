"""Form progress entry point."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from scripts.form_list._helpers.read import read_form_list
from scripts.form_list.models import FormList
from scripts.form_progress._helpers.problems import feature_problems
from scripts.form_progress._helpers.read import read_answers, read_requirements
from scripts.form_progress._helpers.shown import show_requirements
from scripts.form_progress._helpers.summary import progress_text
from scripts.form_progress.constants import ANSWERS_DIRECTORY, PROGRESS_FILE, SHOW_FORMS
from scripts.form_progress.main.required_rows import required_rows
from scripts.form_progress.main.work_out import work_out
from scripts.form_progress.models import Progress
from scripts.hidden_cases._helpers.record import read_record
from scripts.hidden_cases._helpers.source import source_digest
from scripts.hidden_cases.main.standing import standing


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
    for name, requirements in read_requirements(root=root).items():
        problems += feature_problems(form_list=form_list, name=name, requirements=requirements)
        progress[name] = work_out(
            requirements=requirements,
            asked=tuple(required_rows(requirement) for requirement in requirements),
            shown=show_requirements(
                program=arguments.show_forms.resolve(), requirements=requirements
            ),
            answers=read_answers(directory=root / ANSWERS_DIRECTORY / name),
        )
        problems += progress[name].problems
    text: str = progress_text(forms=len(form_list.forms), progress=progress)
    path: Path = root / PROGRESS_FILE
    if arguments.update:
        path.write_text(text, encoding="utf-8")
    elif not path.is_file() or path.read_text(encoding="utf-8") != text:
        problems.append(f"{PROGRESS_FILE} is out of date: run `make form-progress-update`")
    for problem in problems:
        print(f"form progress: {problem}", file=sys.stderr)
    for name in progress:
        print(
            f"form progress: {name}: hidden cases {_hidden(root=root, name=name)}", file=sys.stderr
        )
    print(f"form progress: {'FAILED' if problems else 'passed'}", file=sys.stderr)
    return 1 if problems else 0


def _hidden(*, root: Path, name: str) -> str:
    """Shown and never failed on, so other work does not wait for hidden cases to run again."""
    return standing(
        record=read_record(root=root, form=name), source=source_digest(root=root, form=name)
    )

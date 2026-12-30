"""What the readers and writers make of each requirement now."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path
from typing import Any

from scripts.form_progress.exceptions import ShowFormsError
from scripts.form_progress.models import Requirement, Shown


def show_requirements(*, program: Path, requirements: tuple[Requirement, ...]) -> tuple[Shown, ...]:
    """One result for each requirement, in order."""
    questions: str = "".join(_question(requirement) for requirement in requirements)
    done: subprocess.CompletedProcess[str] = subprocess.run(
        [str(program)], input=questions, capture_output=True, text=True, check=False
    )
    lines: list[str] = done.stdout.splitlines()
    if done.returncode or len(lines) != len(requirements):
        raise ShowFormsError(done.stderr)
    answers: list[dict[str, Any]] = [json.loads(line) for line in lines]
    return tuple(Shown(**answer) for answer in answers)


def _question(requirement: Requirement) -> str:
    """The requirement as one line of the program's input."""
    columns: list[dict[str, Any]] = [
        {"name": name, "decimal": [kind.precision, kind.scale]}
        for name, kind in requirement.columns.items()
    ]
    question: dict[str, Any] = {
        "warehouse": requirement.warehouse,
        "sql": requirement.sql,
        "columns": columns,
    }
    return json.dumps(question) + "\n"

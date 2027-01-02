"""What the readers and writers make of each requirement now."""

from __future__ import annotations

import json
import re
import subprocess
from pathlib import Path
from typing import Any

from scripts.form_progress.constants import BARE_FIELD, DECIMAL, FLOAT, FLOATS, QUOTED, WHOLE
from scripts.form_progress.exceptions import ShowFormsError
from scripts.form_progress.models import LeftOutExample, Requirement, Shown
from scripts.form_requirements.models import DecimalType, FloatType, ListType, WholeType
from scripts.form_requirements.types import NumberType


def show_requirements(
    *, program: Path, requirements: tuple[Requirement | LeftOutExample, ...]
) -> tuple[Shown, ...]:
    """One result for each requirement or example, in order."""
    questions: str = "".join(_question(requirement) for requirement in requirements)
    done: subprocess.CompletedProcess[str] = subprocess.run(
        [str(program)], input=questions, capture_output=True, text=True, check=False
    )
    lines: list[str] = done.stdout.splitlines()
    if done.returncode or len(lines) != len(requirements):
        raise ShowFormsError(done.stderr)
    answers: list[dict[str, Any]] = [json.loads(line) for line in lines]
    return tuple(Shown(**answer) for answer in answers)


def stored_columns(
    *, requirement: Requirement, written: dict[str, Any]
) -> tuple[tuple[str, NumberType], ...]:
    """The types the writer counts on the columns having on its warehouse."""
    return tuple(
        (name, _number_type(kind))
        for name, kind in zip(requirement.columns, written["columns"], strict=True)
    )


def has_bare_field(sql: str) -> bool:
    """A field such as `z.l`, which DuckDB reads as a column where a table is called `z`."""
    return re.search(BARE_FIELD, re.sub(QUOTED, "''", sql)) is not None


def _number_type(kind: dict[str, Any]) -> NumberType:
    if FLOATS in kind:
        return ListType(kind[FLOATS])
    if FLOAT in kind:
        return FloatType(kind[FLOAT])
    return WholeType(*kind[WHOLE]) if WHOLE in kind else DecimalType(*kind[DECIMAL])


def _question(requirement: Requirement | LeftOutExample) -> str:
    """The requirement as one line of the program's input."""
    columns: list[dict[str, Any]] = [
        {"name": name, **_kind(kind)} for name, kind in requirement.columns.items()
    ]
    question: dict[str, Any] = {
        "warehouse": requirement.warehouse,
        "sql": requirement.sql,
        "columns": columns,
    }
    return json.dumps(question) + "\n"


def _kind(kind: NumberType) -> dict[str, Any]:
    if isinstance(kind, ListType):
        return {FLOATS: kind.bits}
    if isinstance(kind, FloatType):
        return {FLOAT: kind.bits}
    if isinstance(kind, WholeType):
        return {WHOLE: [kind.bits, kind.signed]}
    return {DECIMAL: [kind.precision, kind.scale]}

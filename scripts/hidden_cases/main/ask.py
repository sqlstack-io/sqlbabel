"""What each warehouse must be asked."""

from __future__ import annotations

from typing import Any

from scripts.form_progress._helpers.shown import stored_columns
from scripts.form_progress.constants import WAREHOUSES
from scripts.form_progress.models import Shown
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.wholes import whole_name
from scripts.form_requirements.models import WholeType
from scripts.form_requirements.types import NumberType
from scripts.hidden_cases.models import Sealed
from scripts.hidden_cases.types import Question


def ask(*, sealed: Sealed, shown: tuple[Shown, ...]) -> dict[str, list[dict[str, Any]]]:
    """For each warehouse, its own SQL and the SQL written for it, with every row to run it on."""
    rows: dict[str, dict[Question, dict[Row, None]]] = {name: {} for name in WAREHOUSES}
    own: set[tuple[str, Question]] = set()
    for requirement, asked, one in zip(sealed.requirements, sealed.rows, shown, strict=True):
        source: Question = _question(
            sql=requirement.sql, columns=tuple(requirement.columns.items())
        )
        own.add((requirement.warehouse, source))
        rows[requirement.warehouse].setdefault(source, {}).update(dict.fromkeys(asked))
        for name, written in one.written.items():
            if written["sql"]:
                question: Question = _question(
                    sql=written["sql"],
                    columns=stored_columns(requirement=requirement, written=written),
                )
                rows[name].setdefault(question, {}).update(dict.fromkeys(asked))
    asked_of: dict[str, list[dict[str, Any]]] = {}
    for name, questions in rows.items():
        asked_of[name] = [
            {
                "sql": question[0],
                "columns": question[1],
                "answer_type_needed": (name, question) in own,
                "rows": list(asked),
            }
            for question, asked in questions.items()
        ]
    return asked_of


def _question(*, sql: str, columns: tuple[tuple[str, NumberType], ...]) -> Question:
    return sql, tuple(
        (
            name,
            whole_name(kind) if isinstance(kind, WholeType) else (kind.precision, kind.scale),
        )
        for name, kind in columns
    )

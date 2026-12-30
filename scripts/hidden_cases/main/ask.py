"""What each warehouse must be asked."""

from __future__ import annotations

from typing import Any

from scripts.form_progress.constants import WAREHOUSES
from scripts.form_progress.models import Requirement, Shown
from scripts.form_progress.types import Row
from scripts.hidden_cases.models import Sealed

type Question = tuple[str, tuple[tuple[str, tuple[int, int]], ...]]


def ask(*, sealed: Sealed, shown: tuple[Shown, ...]) -> dict[str, list[dict[str, Any]]]:
    """For each warehouse, its own SQL and the SQL written for it, with every row to run it on."""
    rows: dict[str, dict[Question, dict[Row, None]]] = {name: {} for name in WAREHOUSES}
    own: set[tuple[str, Question]] = set()
    for requirement, asked, one in zip(sealed.requirements, sealed.rows, shown, strict=True):
        source: Question = _question(sql=requirement.sql, requirement=requirement)
        own.add((requirement.warehouse, source))
        rows[requirement.warehouse].setdefault(source, {}).update(dict.fromkeys(asked))
        for name, written in one.written.items():
            if written["sql"]:
                question: Question = _question(sql=written["sql"], requirement=requirement)
                rows[name].setdefault(question, {}).update(dict.fromkeys(asked))
    return {
        name: [
            {
                "sql": question[0],
                "columns": question[1],
                "answer_type_needed": (name, question) in own,
                "rows": list(asked),
            }
            for question, asked in questions.items()
        ]
        for name, questions in rows.items()
    }


def _question(*, sql: str, requirement: Requirement) -> Question:
    return sql, tuple(
        (name, (kind.precision, kind.scale)) for name, kind in requirement.columns.items()
    )

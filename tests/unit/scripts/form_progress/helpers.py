"""One requirement, and answers that are right by definition."""

from __future__ import annotations

from dataclasses import replace
from typing import Any

from scripts.form_progress.constants import WAREHOUSES
from scripts.form_progress.main.required_rows import required_rows
from scripts.form_progress.main.work_out import work_out
from scripts.form_progress.models import AnswerFile, Progress, Requirement, SavedAnswers, Shown
from scripts.form_progress.types import Answer, Row
from scripts.form_requirements.models import DecimalType

WRITTEN: str = "written"
RESULT: DecimalType = DecimalType(16, 8)
REQUIREMENT: Requirement = Requirement(
    form="Divide, exact decimal",
    warehouse="snowflake",
    features=("divide",),
    sql="a / b",
    operands=("A", "B"),
    inner=None,
    columns={"A": DecimalType(10, 2), "B": DecimalType(5, 0)},
    constant_type=None,
    result=RESULT,
    answer_type=RESULT,
    rounding="half away from zero",
    on_zero="error",
)
TREE: dict[str, Any] = {
    "operation": "exact divide",
    "dividend": [10, 2],
    "divisor": [5, 0],
    "result": [16, 8],
    "rounding": "half away from zero",
    "on_zero": "error",
    "operands": [{"column": "A"}, {"column": "B"}],
}


WHOLE: Requirement = replace(REQUIREMENT, columns={"A": DecimalType(12, 0), "B": DecimalType(5, 0)})
BY_VALUE: Requirement = replace(
    REQUIREMENT,
    columns={"A": DecimalType(1, 0), "B": DecimalType(1, 0)},
    result=None,
    answer_type=None,
)
NESTED: Requirement = replace(
    REQUIREMENT,
    sql="(a / b) / b",
    operands=(("A", "B"), "B"),
    inner=RESULT,
    result=DecimalType(21, 12),
)
NESTED_TREE: dict[str, Any] = TREE | {
    "dividend": [16, 8],
    "result": [21, 12],
    "operands": [TREE, {"column": "B"}],
}


def right_answers() -> dict[Row, Answer]:
    """A different answer for every required row, and NULL for NULL / 0."""
    rows: tuple[Row, ...] = required_rows(REQUIREMENT)
    return {row: str(number) for number, row in enumerate(rows)} | {(None, "0"): None}


def progress(
    *,
    tree: dict[str, Any],
    own: dict[Row, Answer],
    theirs: dict[Row, Answer],
    differences: list[str],
    requirement: Requirement = REQUIREMENT,
) -> Progress:
    """The requirement, read as `tree` and written for DuckDB, with these saved answers."""
    columns: tuple[tuple[str, DecimalType], ...] = tuple(requirement.columns.items())
    files: dict[str, AnswerFile] = {warehouse: AnswerFile(saved={}) for warehouse in WAREHOUSES}
    files["snowflake"].saved[requirement.sql, columns] = SavedAnswers(own, RESULT)
    files["duckdb"].saved[WRITTEN, columns] = SavedAnswers(theirs, None)
    shown: Shown = Shown(
        tree=tree,
        unread=None,
        written={"duckdb": {"sql": WRITTEN, "differences": differences, "refused": None}},
    )
    return work_out(
        requirements=(requirement,),
        asked=(required_rows(requirement),),
        shown=(shown,),
        answers=files,
    )

"""One hidden case, sealed, and answers for it."""

from __future__ import annotations

import json
from pathlib import Path

from scripts.form_progress.models import Shown
from scripts.hidden_cases.models import Recorded, Sealed
from tests.unit.scripts.form_progress.helpers import REQUIREMENT, TREE

SEALED: Sealed = Sealed("seal", "divide", (REQUIREMENT,), ((("1", "3"),),))
ATTEMPT: Recorded = Recorded("attempt", "seal", "first", "", "", "", "first source")


def shown(sql: str) -> tuple[Shown, ...]:
    written: dict[str, object] = {
        "sql": sql,
        "columns": [{"decimal": [10, 2]}, {"decimal": [5, 0]}],
        "differences": [],
        "refused": None,
    }
    return (Shown(tree=TREE, unread=None, written={"duckdb": written}),)


def save(*, directory: Path, duckdb: str) -> None:
    columns: list[object] = [["A", [10, 2]], ["B", [5, 0]]]
    for name, sql, answer in (
        ("snowflake", REQUIREMENT.sql, "0.33333333"),
        ("duckdb", "written", duckdb),
    ):
        expression: dict[str, object] = {
            "sql": sql,
            "columns": columns,
            "answer_type": [16, 8],
            "inputs": 0,
            "answers": [answer],
        }
        document: dict[str, object] = {"inputs": [[["1", "3"]]], "expressions": [expression]}
        (directory / f"{name}.json").write_text(json.dumps(document), encoding="utf-8")

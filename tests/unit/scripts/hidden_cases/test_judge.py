"""When a pass may be renewed on later code."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from scripts.form_progress.models import Shown
from scripts.hidden_cases.exceptions import HiddenCasesError
from scripts.hidden_cases.main.judge import judge
from scripts.hidden_cases.models import Code, Recorded, Sealed
from tests.unit.scripts.form_progress.helpers import REQUIREMENT, TREE
from tests.unit.scripts.hidden_cases._test_types import RenewalTestCase

_SEALED: Sealed = Sealed("seal", "divide", (REQUIREMENT,), ((("1", "3"),),))
_ATTEMPT: Recorded = Recorded("attempt", "seal", "first", "", "", "", "first source")


def _shown(sql: str) -> tuple[Shown, ...]:
    written: dict[str, object] = {"sql": sql, "differences": [], "refused": None}
    return (Shown(tree=TREE, unread=None, written={"duckdb": written}),)


def _save(*, directory: Path, duckdb: str) -> None:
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


@pytest.mark.parametrize(
    "test_case",
    (
        RenewalTestCase("the same SQL and answers", "written", "0.33333333", "passed"),
        RenewalTestCase("other SQL, which nobody ran", "rewritten", "0.33333333", "failed"),
        RenewalTestCase("other answers", "written", "0.333333330", "failed"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_pass_when_the_code_changes_then_only_the_same_run_renews_it(
    tmp_path: Path, test_case: RenewalTestCase
) -> None:
    _save(directory=tmp_path, duckdb="0.33333333")
    first: dict[str, str] = judge(
        sealed=_SEALED,
        code=Code("first", "first source"),
        shown=_shown("written"),
        answers=tmp_path,
        record=(_ATTEMPT,),
    )
    passed: Recorded = Recorded(
        "result",
        "seal",
        "first",
        first["outcome"].strip('"'),
        first["made"].strip('"'),
        first["answers"].strip('"'),
        "first source",
    )
    _save(directory=tmp_path, duckdb=test_case.answer)
    again: dict[str, str] = judge(
        sealed=_SEALED,
        code=Code("later", "later source"),
        shown=_shown(test_case.sql),
        answers=tmp_path,
        record=(_ATTEMPT, passed),
    )
    assert passed.outcome == "passed"
    assert again["outcome"].strip('"') == test_case.expected_outcome


def test_given_cases_sealed_on_other_code_when_first_judged_then_they_are_refused(
    tmp_path: Path,
) -> None:
    _save(directory=tmp_path, duckdb="0.33333333")
    with pytest.raises(HiddenCasesError):
        judge(
            sealed=_SEALED,
            code=Code("later", "later source"),
            shown=_shown("written"),
            answers=tmp_path,
            record=(_ATTEMPT,),
        )

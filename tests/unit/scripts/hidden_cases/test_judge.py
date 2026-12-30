"""When a pass may be renewed on later code."""

from __future__ import annotations

from dataclasses import replace
from pathlib import Path

import pytest

from scripts.hidden_cases.exceptions import HiddenCasesError
from scripts.hidden_cases.main.judge import judge
from scripts.hidden_cases.models import Code, Recorded
from tests.unit.scripts.hidden_cases._test_types import FirstRunTestCase, RenewalTestCase
from tests.unit.scripts.hidden_cases.helpers import ATTEMPT, SEALED, save, shown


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
    save(directory=tmp_path, duckdb="0.33333333")
    first: dict[str, str] = judge(
        sealed=SEALED,
        code=Code("first", "first source"),
        shown=shown("written"),
        answers=tmp_path,
        record=(ATTEMPT,),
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
    save(directory=tmp_path, duckdb=test_case.answer)
    again: dict[str, str] = judge(
        sealed=SEALED,
        code=Code("later", "later source"),
        shown=shown(test_case.sql),
        answers=tmp_path,
        record=(ATTEMPT, passed),
    )
    assert passed.outcome == "passed"
    assert again["outcome"].strip('"') == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        FirstRunTestCase("other code", "seal", "later source", "the first run must be on"),
        FirstRunTestCase("other cases", "another seal", "first source", "not the last ones sealed"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_seal_when_first_judged_on_anything_else_then_it_is_refused(
    tmp_path: Path, test_case: FirstRunTestCase
) -> None:
    save(directory=tmp_path, duckdb="0.33333333")
    with pytest.raises(HiddenCasesError, match=test_case.expected_reason):
        judge(
            sealed=replace(SEALED, digest=test_case.digest),
            code=Code("later", test_case.source),
            shown=shown("written"),
            answers=tmp_path,
            record=(ATTEMPT,),
        )

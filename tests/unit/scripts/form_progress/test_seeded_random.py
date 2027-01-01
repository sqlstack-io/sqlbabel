"""A random number from a seed: the same call on its own warehouse, and nothing on any other."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.compare import direction_outcome
from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.constants import WAREHOUSES
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.main.seeded.is_seeded_number import is_seeded_number
from scripts.form_progress.models import AnswerFile, SavedAnswers, Shown
from tests.unit.scripts.form_progress._test_types import (
    SeededNumberTestCase,
    SeededOutcomeTestCase,
)

_FILE: str = """
form = "Random number from a fixed seed"

[[requirement]]
warehouse = "databricks"
features = ["rand"]
sql = "rand(-9007199254740993)"
operation = "random number from a seed"
operands = ["-9007199254740993"]
function = "databricks rand"
types = [{ result = "float64" }]
"""
_KEPT: str = "rand((-9007199254740993))"


@pytest.mark.parametrize(
    "test_case",
    (
        SeededOutcomeTestCase("kept", "databricks", _KEPT, "0.25", "kept_as_written"),
        SeededOutcomeTestCase(
            "random is another call", "databricks", "random((-9007199254740993))", "0.25", "wrong"
        ),
        SeededOutcomeTestCase(
            "the seed beside it", "databricks", "rand((-9007199254740992))", "0.25", "wrong"
        ),
        SeededOutcomeTestCase("a number it cannot give", "databricks", _KEPT, "1.0", "wrong"),
        SeededOutcomeTestCase(
            "SQL nobody asked", "databricks", _KEPT, "0.25", "not_tested", saved=1
        ),
        SeededOutcomeTestCase("NULL", "databricks", _KEPT, None, "wrong"),
        SeededOutcomeTestCase("refused elsewhere", "snowflake", None, "0.25", "refused"),
        SeededOutcomeTestCase("SQL elsewhere", "snowflake", _KEPT, "0.25", "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_seeded_call_when_sql_is_judged_then_only_the_same_call_is_kept(
    test_case: SeededOutcomeTestCase,
) -> None:
    (requirement,) = parse_requirements(_FILE)
    saved: SavedAnswers = SavedAnswers(answers={(): test_case.answer}, answer_type=None)
    asked: tuple[str, ...] = (requirement.sql, _KEPT)[: test_case.saved]
    file: AnswerFile = AnswerFile(saved={(sql, ()): saved for sql in asked})
    answers: dict[str, AnswerFile] = dict.fromkeys(WAREHOUSES, file)
    shown: Shown = Shown(
        tree={}, unread=None, written={test_case.target: {"sql": test_case.sql, "columns": []}}
    )
    assert (
        direction_outcome(
            requirement=requirement,
            rows=required_rows(requirement),
            shown=shown,
            target=test_case.target,
            answers=answers,
        )
        == test_case.expected_outcome
    )


@pytest.mark.parametrize(
    "test_case",
    (
        SeededNumberTestCase("0 from rand", "databricks rand", "0.0", True),
        SeededNumberTestCase("1 from rand", "databricks rand", "1.0", False),
        SeededNumberTestCase("below 0 from random", "databricks random", "-0.5", False),
        SeededNumberTestCase("below 0 from randn", "databricks randn", "-3.5", True),
        SeededNumberTestCase("NaN from randn", "databricks randn", "NaN", False),
        SeededNumberTestCase("smallest", "snowflake random", "-9223372036854775808", True),
        SeededNumberTestCase("past 64 bits", "snowflake random", "9223372036854775808", False),
        SeededNumberTestCase("a fraction", "snowflake random", "0.5", False),
        SeededNumberTestCase("a failure", "snowflake random", {"error": "out of range"}, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_function_when_it_answers_then_only_its_own_type_and_range_pass(
    test_case: SeededNumberTestCase,
) -> None:
    assert (
        is_seeded_number(function=test_case.function, answer=test_case.answer)
        is test_case.expected_number
    )

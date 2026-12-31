"""Which answers of a reader show that left-out SQL is refused."""

from __future__ import annotations

import pytest

from scripts.form_progress.main.progress.left_out_problems import left_out_problems
from scripts.form_progress.models import LeftOutExample, NotCovered, Shown
from scripts.form_requirements.models import FloatType, WholeType
from tests.unit.scripts.form_progress._test_types import LeftOutTestCase

_CLAIM: str = "a whole-number column"
_CLAIMS: dict[str, str] = {_CLAIM: "next"}
_READ: Shown = Shown(tree={"column": "a"}, unread=None, written={})
_REFUSED: Shown = Shown(tree=None, unread="UnsupportedTypes", written={})
_NOT_PARSED: Shown = Shown(tree=None, unread="expected an expression", written={})
_EXAMPLES: tuple[LeftOutExample, ...] = (
    LeftOutExample(_CLAIM, "duckdb", "floor(a)", {"a": WholeType(64, signed=True)}, True),
    LeftOutExample(_CLAIM, "duckdb", "floor(a)", {"a": FloatType(64)}, False),
)
_ON_WHOLE: str = f"floor: duckdb: floor(a) on {_EXAMPLES[0].columns}"
_ON_FLOAT: str = f"floor: duckdb: floor(a) on {_EXAMPLES[1].columns}"


@pytest.mark.parametrize(
    "test_case",
    (
        LeftOutTestCase("refused beside SQL that is read", _CLAIMS, (_REFUSED, _READ), []),
        LeftOutTestCase(
            "read after all",
            _CLAIMS,
            (_READ, _READ),
            [f"{_ON_WHOLE} is read, but left out: {_CLAIM}"],
        ),
        LeftOutTestCase(
            "not parsed, which proves nothing about the reader",
            _CLAIMS,
            (_NOT_PARSED, _READ),
            [f"{_ON_WHOLE} must be refused by the reader itself: expected an expression"],
        ),
        LeftOutTestCase(
            "a reader that refuses everything",
            _CLAIMS,
            (_REFUSED, _REFUSED),
            [f"{_ON_FLOAT} must be read: UnsupportedTypes"],
        ),
        LeftOutTestCase(
            "a claim without SQL",
            _CLAIMS | {"a column of dates": "next"},
            (_REFUSED, _READ),
            ["floor: no SQL shows that this is refused: a column of dates"],
        ),
        LeftOutTestCase(
            "SQL for a claim that is gone",
            {},
            (_REFUSED, _READ),
            [f"floor: there is SQL for something not left out: {_CLAIM}"],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_left_out_sql_when_checked_then_only_the_readers_own_refusal_counts(
    test_case: LeftOutTestCase,
) -> None:
    problems: list[str] = left_out_problems(
        name="floor",
        not_covered=NotCovered(features={}, columns=test_case.claims),
        examples=_EXAMPLES,
        shown=test_case.shown,
    )
    assert problems == test_case.expected_problems

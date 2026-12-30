"""Which entry of a form's record decides."""

from __future__ import annotations

import pytest

from scripts.hidden_cases.main.standing import standing
from scripts.hidden_cases.models import Recorded
from tests.unit.scripts.hidden_cases._test_types import StandingTestCase

_FIRST: Recorded = Recorded("attempt", "one", "h", "", "", "", "now")
_PASSED: Recorded = Recorded("result", "one", "h", "passed", "", "", "now")
_FAILED: Recorded = Recorded("result", "one", "h", "failed", "", "", "now")
_PASSED_BEFORE: Recorded = Recorded("result", "one", "h", "passed", "", "", "before")
_SECOND: Recorded = Recorded("attempt", "two", "h", "", "", "", "now")
_SECOND_FAILED: Recorded = Recorded("result", "two", "h", "failed", "", "", "now")


@pytest.mark.parametrize(
    "test_case",
    (
        StandingTestCase("nothing recorded", (), "none recorded"),
        StandingTestCase("sealed", (_FIRST,), "sealed, not judged"),
        StandingTestCase("passed", (_FIRST, _PASSED), "passed"),
        StandingTestCase(
            "a newer attempt not judged yet hides the old pass",
            (_FIRST, _PASSED, _SECOND),
            "sealed, not judged",
        ),
        StandingTestCase(
            "a newer attempt that failed hides the old pass",
            (_FIRST, _PASSED, _SECOND, _SECOND_FAILED),
            "failed",
        ),
        StandingTestCase(
            "an old result added again after a newer attempt does not count",
            (_FIRST, _PASSED, _SECOND, _PASSED),
            "sealed, not judged",
        ),
        StandingTestCase(
            "judging failed cases again does not undo it", (_FIRST, _FAILED, _PASSED), "failed"
        ),
        StandingTestCase("the code changed", (_FIRST, _PASSED_BEFORE), "passed, but on other code"),
        StandingTestCase("and was renewed", (_FIRST, _PASSED_BEFORE, _PASSED), "passed"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_record_when_read_then_only_the_last_attempt_counts(
    test_case: StandingTestCase,
) -> None:
    assert standing(record=test_case.record, source="now") == test_case.expected_standing

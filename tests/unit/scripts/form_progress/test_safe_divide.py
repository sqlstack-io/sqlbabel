"""What a divide that does not fail on zero gives."""

from __future__ import annotations

from dataclasses import replace
from fractions import Fraction

import pytest

from scripts.form_progress._helpers.meaning import right_answer
from scripts.form_progress.models import Requirement, Step
from tests.unit.scripts.form_progress._test_types import SafeDivideTestCase
from tests.unit.scripts.form_progress.helpers import DIVIDE_STEP, REQUIREMENT


@pytest.mark.parametrize(
    "test_case",
    (
        SafeDivideTestCase("NULL on zero", "NULL", ("1", "0"), None),
        SafeDivideTestCase("0 on zero", "zero", ("1", "0"), Fraction(0)),
        SafeDivideTestCase("0 over 0", "zero", ("0", "0"), Fraction(0)),
        SafeDivideTestCase("NULL over 0", "zero", (None, "0"), None),
        SafeDivideTestCase("over NULL", "zero", ("1", None), None),
        SafeDivideTestCase("over NULL as zero", "zero even for NULL", ("1", None), Fraction(0)),
        SafeDivideTestCase("NULL over NULL", "zero even for NULL", (None, None), None),
        SafeDivideTestCase("an ordinary divide", "zero", ("3", "4"), Fraction(3, 4)),
    ),
    ids=lambda case: case.description,
)
def test_given_a_safe_divide_when_worked_out_then_only_its_own_rule_gives_zero(
    test_case: SafeDivideTestCase,
) -> None:
    step: Step = replace(
        DIVIDE_STEP, settings=DIVIDE_STEP.settings | {"on_zero": test_case.on_zero}
    )
    requirement: Requirement = replace(REQUIREMENT, asks=step)
    assert (
        right_answer(requirement=requirement, row=test_case.row).number == test_case.expected_number
    )

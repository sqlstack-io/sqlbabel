"""Which features a form's requirements may leave out."""

from __future__ import annotations

import pytest

from scripts.form_list.models import Form, FormList, Placement
from scripts.form_progress._helpers.problems import feature_problems
from scripts.form_progress.constants import WAREHOUSES
from tests.unit.scripts.form_progress._test_types import FeatureTestCase
from tests.unit.scripts.form_progress.helpers import SUBTRACT


@pytest.mark.parametrize(
    "test_case",
    (
        FeatureTestCase("said nowhere", {}, ["Subtract: no requirement covers weekday"]),
        FeatureTestCase("left out with a reason", {"weekday": "waits for dates"}, []),
        FeatureTestCase(
            "left out, but covered",
            {"weekday": "waits for dates", "subtract": "later"},
            ["Subtract: subtract is covered and left out"],
        ),
        FeatureTestCase(
            "a name that is not the feature's",
            {"week day": "waits for dates"},
            [
                "Subtract: no requirement covers weekday",
                "Subtract: week day is left out but not listed under this form",
            ],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_feature_no_requirement_covers_when_checked_then_it_must_be_left_out_in_writing(
    test_case: FeatureTestCase,
) -> None:
    nothing: Placement = Placement(frozenset(), frozenset(), frozenset(), {}, {}, {}, frozenset())
    listed: Placement = Placement(
        catalogued=frozenset(),
        current=frozenset(),
        pages=frozenset(),
        listed={"subtract": ("Subtract",), "weekday": ("Subtract", "Day of week")},
        refused={},
        tested_on={},
        notes=frozenset(),
    )
    form_list: FormList = FormList(
        forms=(Form("Subtract", "numbers", "snowflake", "duckdb"),),
        groups={},
        refusals=frozenset(),
        types_entry="",
        total_forms=1,
        totals={},
        spelled=(),
        placements=dict.fromkeys(WAREHOUSES, nothing) | {"snowflake": listed},
    )
    problems: list[str] = feature_problems(
        form_list=form_list,
        name="subtract",
        requirements=(SUBTRACT,),
        left_out=test_case.left_out,
    )
    assert problems == test_case.expected_problems

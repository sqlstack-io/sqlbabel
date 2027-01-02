"""Which features a form's requirements may leave out."""

from __future__ import annotations

import pytest

from scripts.form_list.models import Form, FormList, Placement
from scripts.form_progress._helpers.problems import feature_problems
from scripts.form_progress._helpers.shown import has_bare_field
from scripts.form_progress.constants import WAREHOUSES
from tests.unit.scripts.form_progress._test_types import BareFieldTestCase, FeatureTestCase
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


@pytest.mark.parametrize(
    "test_case",
    (
        BareFieldTestCase("a field of a lambda's own name", "lambda z: z.l + 1)[1]", True),
        BareFieldTestCase("the same, after an operator", "lambda v: 1-v.n", True),
        BareFieldTestCase("a field of a name in parentheses", "lambda z: (z).l / (z).r", False),
        BareFieldTestCase("a column of a table, in quotes", 'abs("z"."l")', False),
        BareFieldTestCase("the same text in a column's name", 'abs("z.l")', False),
        BareFieldTestCase("the same text in a value", "error('see z.l')", False),
        BareFieldTestCase("a number with an exponent", "1.5e3 + 2.e1", False),
    ),
    ids=lambda case: case.description,
)
def test_given_duckdb_sql_when_checked_then_only_a_field_it_can_read_as_a_column_is_found(
    test_case: BareFieldTestCase,
) -> None:
    assert has_bare_field(test_case.sql) is test_case.expected_is_found

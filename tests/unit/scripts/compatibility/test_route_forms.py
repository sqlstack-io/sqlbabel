"""A row observation, a rejection and an empty result are different witnesses."""

import pytest

from scripts.compatibility._helpers.compose import _policy_gap
from scripts.compatibility._helpers.route_forms import route_forms
from scripts.compatibility._helpers.route_rows import same_rows
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import (
    RouteFormTestCase,
    RouteOrderTestCase,
    RoutePolicyTestCase,
)


@pytest.mark.parametrize(
    "test_case",
    (
        RoutePolicyTestCase("nonempty exact replay", "rows", (), None),
        RoutePolicyTestCase("empty is not a witness", "empty", (), "reader_not_exact"),
        RoutePolicyTestCase("different values", "target_mismatch", (), "reader_not_exact"),
        RoutePolicyTestCase("unchanged loud guard", "rows", ("numeric_range",), None),
        RoutePolicyTestCase("missing policy", "rows", ("unknown",), "reader_notice_unproved"),
        RoutePolicyTestCase("unfixed clock", "rows", ("current_time",), "reader_clock_unproved"),
    ),
    ids=lambda case: case.description,
)
def test_given_shape_only_when_replayed_then_require_nonempty_rows_and_verified_policy(
    test_case: RoutePolicyTestCase,
) -> None:
    row: Row = {
        "baseline_statement": {"outcome": "shape_only"},
        "conversion": {
            "raises": {},
            "provenance": {"divergences": dict.fromkeys(test_case.notices, ["fn:ABS"])},
        },
        "overrides": [],
        "expected_divergence": None,
    }
    rules: Row = {
        "numeric_range": {"default": "allow", "failure": "loud"},
        "current_time": {"default": "allow", "failure": "value"},
    }
    assert (
        _policy_gap(
            row=row, program={}, previous=None, observed=test_case.observation, rules=(rules, {})
        )
        == test_case.expected_gap
    )


@pytest.mark.parametrize(
    "test_case",
    (
        RouteOrderTestCase("reordered bag", "Bag", False, True),
        RouteOrderTestCase("ordered", "Ordered", False, False),
        RouteOrderTestCase("changed multiplicity", "Bag", None, False),
    ),
    ids=lambda case: case.description,
)
def test_given_repeated_rows_when_comparing_then_only_bag_order_is_ignored(
    test_case: RouteOrderTestCase,
) -> None:
    left: list[tuple] = [(None,), (False,), (False,)]
    right: list[tuple] = [(False,), (None,), (test_case.last,)]
    assert same_rows(order=test_case.order, left=left, right=right) == test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        RouteFormTestCase("empty only", "empty", "empty", "rows", "partial"),
        RouteFormTestCase("nonempty witness", "rows", "empty", "rows", "candidate"),
        RouteFormTestCase("unmet link", "rows", "writer_refused", "rows", "partial"),
        RouteFormTestCase("wrong obligation", "rows", "rows", "rejection", "partial"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_met_obligation_when_composing_then_every_link_and_a_witness_are_required(
    test_case: RouteFormTestCase,
) -> None:
    obligation: Row = {
        "id": "o",
        "form": "f",
        "required": True,
        "kind": "type",
        "expects": test_case.expects,
        "cases": ["cases/a"],
    }
    index: Row = {
        "catalogue": [{"id": "f", "state": "matching", "statements": 2}],
        "states": {"o": "met"},
        "forms": {"a": ["f"], "b": ["f"]},
        "obligations": [obligation],
    }
    cases: dict[str, Row] = {"a": {"reason": test_case.first}, "b": {"reason": test_case.second}}
    assert route_forms(index=index, cases=cases)["f"]["state"] == test_case.expected_state

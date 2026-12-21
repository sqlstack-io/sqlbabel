"""A row observation, a rejection and an empty result are different witnesses."""

import pytest

from scripts.compatibility._helpers.route_forms import route_forms
from scripts.compatibility._helpers.route_rows import same_rows
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import RouteFormTestCase, RouteOrderTestCase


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

"""BigQuery installed inside the guard leaves the shared grammar-obligations modules as it found them."""

from __future__ import annotations

import pytest

from scripts.grammar_obligations._helpers.shared_state import restored_shared_state
from scripts.syntax_obligations_bigquery._helpers.adapt import install
from tests.unit.scripts.syntax_obligations_bigquery._test_types import (
    RestoredStateTestCase,
)
from tests.unit.scripts.syntax_obligations_bigquery.helpers import ROOT, shared_snapshot


@pytest.mark.parametrize(
    "test_case",
    (
        RestoredStateTestCase(
            description="every shared name and family style is as it was after BigQuery installs inside the guard",
            expected_same={
                "scripts.grammar_obligations.constants": True,
                "scripts.grammar_obligations._helpers.grammar": True,
                "scripts.grammar_obligations._helpers.obligations": True,
                "FAMILY_STYLES": True,
            },
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_bigquery_installed_inside_the_guard_when_it_exits_then_the_shared_modules_are_unchanged(
    test_case: RestoredStateTestCase,
) -> None:
    before: dict[str, dict[str, object]] = shared_snapshot()

    with restored_shared_state():
        install(ROOT)
    after: dict[str, dict[str, object]] = shared_snapshot()

    assert {name: after[name] == before[name] for name in before} == test_case.expected_same

"""The audit reads a source spelling through a line's optional parts and choices."""

from __future__ import annotations

import pytest

from scripts.syntax_catalogue_clickhouse._helpers.audit import line_paths, written
from tests.unit.scripts.syntax_catalogue_clickhouse._test_types import ReadsTestCase

LINE: str = "SYSTEM { CLEAR | DROP } [ TEXT ] INDEX CACHE [ ON CLUSTER <cluster> ]"


@pytest.mark.parametrize(
    "test_case",
    (
        ReadsTestCase("one alternative of a choice", LINE, "SYSTEM DROP INDEX CACHE", True),
        ReadsTestCase("through an optional word", LINE, "DROP TEXT INDEX", True),
        ReadsTestCase("across a placeholder", "A <x> B", "A B", True),
        ReadsTestCase("two alternatives of one choice", LINE, "SYSTEM CLEAR DROP", False),
        ReadsTestCase("words out of order", LINE, "INDEX TEXT", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_catalogue_line_when_a_spelling_is_looked_up_then_only_a_path_through_it_counts(
    test_case: ReadsTestCase,
) -> None:
    assert (
        written(lines=[line_paths(test_case.line)], text=test_case.text)
        is test_case.expected_written
    )

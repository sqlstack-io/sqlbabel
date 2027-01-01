"""The random rows of a hidden case on a list column."""

from __future__ import annotations

import pytest

from tests.unit.scripts.hidden_cases._test_types import ListRowsTestCase
from tests.unit.scripts.hidden_cases.helpers import drawn_lists

_FILE: str = """
form = "Length"

[[requirement]]
warehouse = "{warehouse}"
features = ["length"]
sql = "length"
operation = "length of a list as a vector"
operands = ["a"]
of = "largest size"
past = "infinity or zero"
list_nulls = "possible"
types = [{{ a = "float64 list", result = "float64" }}]
"""


@pytest.mark.parametrize(
    "test_case",
    (
        ListRowsTestCase("BigQuery", "bigquery", True),
        ListRowsTestCase("ClickHouse holds no NULL in a list", "clickhouse", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_list_column_when_rows_are_drawn_then_null_is_only_where_it_can_be(
    test_case: ListRowsTestCase,
) -> None:
    texts: list[str | None] = drawn_lists(_FILE.format(warehouse=test_case.warehouse))
    written: list[str] = list(filter(None, texts))
    assert None not in texts
    assert any("NULL" in text for text in written) is test_case.expected_null_inside
    assert max(text.count(",") for text in written) > 50

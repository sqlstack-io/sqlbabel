"""Warehouse results rewritten as sqlbabel step-prove writes DuckDB's, so equal results hash alike."""

from __future__ import annotations

import pytest

from scripts.step_proofs._helpers.results import normalized
from tests.unit.scripts.step_proofs._test_types import NormalizedTestCase


@pytest.mark.parametrize(
    "test_case",
    (
        NormalizedTestCase(
            "ClickHouse's escaped slashes and non-ASCII text, and its spacing",
            '["a\\/b", "\\u00e9"]\n[null]\n',
            '["a/b","é"]\n[null]\n',
        ),
        NormalizedTestCase(
            "blank lines dropped, row order kept",
            '["2"]\n\n["1"]\n',
            '["2"]\n["1"]\n',
        ),
        NormalizedTestCase(
            "an error line quoting U+2028 and U+2029 stays one line",
            '{"error": "near \'x\u2028y\u2029z\'"}\n',
            '{"error":"near \'x\u2028y\u2029z\'"}\n',
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_warehouse_rows_when_normalizing_then_they_match_duckdb_s_spelling(
    test_case: NormalizedTestCase,
) -> None:
    text: str = normalized(test_case.text)
    assert text == test_case.expected_text, test_case.description

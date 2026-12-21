"""The DuckDB catalogue reads its engine extract from the DuckDB release the repository installs."""

from __future__ import annotations

import pytest

from scripts.syntax_catalogue_duckdb._helpers.fetch import engine_extract
from tests.unit.scripts.syntax_catalogue_duckdb._test_types import EngineExtractTestCase


@pytest.mark.parametrize(
    "test_case",
    (
        EngineExtractTestCase(description="functions", extract="functions", expected_width=6),
        EngineExtractTestCase(description="keywords", extract="keywords", expected_width=2),
        EngineExtractTestCase(description="types", extract="types", expected_width=2),
    ),
    ids=lambda case: case.description,
)
def test_given_the_installed_duckdb_when_extracting_then_each_catalog_has_rows(
    test_case: EngineExtractTestCase,
) -> None:
    rows: list[list[object]] = engine_extract()[test_case.extract]

    assert rows
    assert {len(row) for row in rows} == {test_case.expected_width}

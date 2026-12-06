"""Every dialect's syntax obligation builder is one that CI runs with --check."""

from __future__ import annotations

import pytest

from tests.unit.scripts.grammar_obligations._test_types import CheckedBuildersTestCase
from tests.unit.scripts.grammar_obligations.helpers import (
    builder_dialects,
    case_check_dialects,
    makefile_text,
)


@pytest.mark.parametrize(
    "test_case",
    (
        CheckedBuildersTestCase(
            description=(
                "each builder, keyed by dialect, is in dialect-cases or has its own target; "
                "SQLite, PostgreSQL and DuckDB are pending until their pins are checked"
            ),
            expected_routes={
                "bigquery": (True, False),
                "clickhouse": (True, False),
                "databricks": (True, False),
                "snowflake": (False, True),
                "sqlite": (False, False),
                "postgres": (False, False),
                "duckdb": (False, False),
            },
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_the_builders_when_ci_runs_then_each_check_runs_where_expected(
    test_case: CheckedBuildersTestCase,
) -> None:
    routes: dict[str, tuple[bool, bool]] = {
        dialect: (
            dialect in case_check_dialects(),
            f"build_syntax_obligations_{dialect} --check" in makefile_text(),
        )
        for dialect in builder_dialects()
    }
    assert routes == test_case.expected_routes

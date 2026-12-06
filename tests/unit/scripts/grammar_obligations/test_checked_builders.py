"""Every dialect's syntax obligation builder is one that CI runs with --check."""

from __future__ import annotations

import pytest

from tests.unit.scripts.grammar_obligations._test_types import (
    BuilderSetTestCase,
    CheckedBuilderTestCase,
)
from tests.unit.scripts.grammar_obligations.helpers import (
    builder_dialects,
    case_check_dialects,
    makefile_text,
)


@pytest.mark.parametrize(
    "test_case",
    (
        BuilderSetTestCase(
            description="every builder has a case below, so a new dialect cannot skip the check",
            expected_dialects=frozenset(
                {
                    "bigquery",
                    "clickhouse",
                    "databricks",
                    "duckdb",
                    "postgres",
                    "snowflake",
                    "sqlite",
                }
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_the_scripts_when_listed_then_the_builders_are_the_known_dialects(
    test_case: BuilderSetTestCase,
) -> None:
    assert builder_dialects() == test_case.expected_dialects


@pytest.mark.parametrize(
    "test_case",
    (
        CheckedBuilderTestCase("BigQuery", "bigquery", True, False),
        CheckedBuilderTestCase("ClickHouse", "clickhouse", True, False),
        CheckedBuilderTestCase("Databricks", "databricks", True, False),
        CheckedBuilderTestCase("Snowflake, through syntax-obligations", "snowflake", False, True),
        CheckedBuilderTestCase("SQLite, pending its sorted pin", "sqlite", False, False),
        CheckedBuilderTestCase("PostgreSQL, pending its --check", "postgres", False, False),
        CheckedBuilderTestCase("DuckDB, pending its checked pin", "duckdb", False, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_dialect_builder_when_ci_runs_then_its_check_runs_where_expected(
    test_case: CheckedBuilderTestCase,
) -> None:
    assert (
        test_case.dialect in case_check_dialects(),
        f"build_syntax_obligations_{test_case.dialect} --check" in makefile_text(),
    ) == (test_case.expected_listed, test_case.expected_own_target)

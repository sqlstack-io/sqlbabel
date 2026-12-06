"""Each dialect's obligation build is byte-identical whichever dialects were built before it in the process."""

from __future__ import annotations

import pytest

from tests.unit.scripts.grammar_obligations._test_types import OneProcessTestCase


@pytest.mark.parametrize(
    "test_case",
    (
        OneProcessTestCase(
            description="BigQuery",
            dialect="bigquery",
            unisolated=False,
            expected_outcomes=["exit 0", "exit 0"],
        ),
        OneProcessTestCase(
            description="ClickHouse",
            dialect="clickhouse",
            unisolated=False,
            expected_outcomes=["exit 0", "exit 0"],
        ),
        OneProcessTestCase(
            description="Databricks, whose build does not yet run on the shared modules as imported",
            dialect="databricks",
            unisolated=True,
            expected_outcomes=["exit 0", "exit 0"],
        ),
        OneProcessTestCase(
            description="DuckDB",
            dialect="duckdb",
            unisolated=False,
            expected_outcomes=["exit 0", "exit 0"],
        ),
        OneProcessTestCase(
            description="PostgreSQL",
            dialect="postgres",
            unisolated=False,
            expected_outcomes=["exit 0", "exit 0"],
        ),
        OneProcessTestCase(
            description="Snowflake, whose build does not yet run on the shared modules as imported",
            dialect="snowflake",
            unisolated=True,
            expected_outcomes=["exit 0", "exit 0"],
        ),
        OneProcessTestCase(
            description="SQLite",
            dialect="sqlite",
            unisolated=False,
            expected_outcomes=["exit 0", "exit 0"],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_every_dialect_built_forward_then_in_reverse_in_one_process_when_checked_then_none_is_stale(
    test_case: OneProcessTestCase,
    one_process_checks: dict[str, list[str]],
    request: pytest.FixtureRequest,
) -> None:
    request.applymarker(
        pytest.mark.xfail(condition=test_case.unisolated, reason=test_case.description, strict=True)
    )

    assert one_process_checks[test_case.dialect] == test_case.expected_outcomes

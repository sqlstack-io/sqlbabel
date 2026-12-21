"""Typed COUNT witnesses cannot transfer to another input or aggregation."""

import pytest

from scripts.compatibility.types import Row
from scripts.constructs._helpers.count_contracts import count_program
from tests.unit.scripts.compatibility._test_types import CountTestCase


@pytest.mark.parametrize(
    "test_case",
    (
        CountTestCase("input scale", "12,2", "12,1"),
        CountTestCase("output scale", "18,0", "18,1"),
        CountTestCase("include zero", "< 0", "<= 0"),
        CountTestCase("count nulls", "THEN 1 END", "THEN 1 ELSE 0 END"),
        CountTestCase("deduplicate", "UNION ALL", "UNION"),
    ),
    ids=lambda case: case.description,
)
def test_given_decimal_count_when_setup_or_cast_changes_then_require_another_proof(
    test_case: CountTestCase,
) -> None:
    column: Row = {"type": "NUMBER(12,2)", "cells": ["-1", "NULL"]}
    body: str = (
        'SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", CAST(-1 AS DECIMAL(12,2)) AS "X" '
        "UNION ALL SELECT CAST(2 AS DECIMAL(1,0)), CAST(NULL AS DECIMAL(12,2))"
    )
    setup: str = f'CREATE TEMPORARY TABLE "ORDERS" AS {body}'
    query: Row = {
        "setup": [setup],
        "sql": (
            f'WITH "INPUT" AS ({body}) SELECT (SELECT CAST(COUNT(CASE WHEN v < 0 THEN 1 END) '
            'AS DECIMAL(18,0)) FROM (SELECT "ORDERS"."X" AS "X" FROM "ORDERS") '
            'AS metric_input(v)) AS "R"'
        ),
    }
    target: str = (
        "WITH `INPUT` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `ORDINAL`, "
        "CAST(CAST('-1' AS INT) AS DECIMAL(12,2)) AS `X` UNION ALL SELECT "
        "CAST(CAST('2' AS INT) AS DECIMAL(1,0)) AS `ORDINAL`, CAST(NULL AS DECIMAL(12,2)) AS `X`) "
        "SELECT CAST(COUNT(CASE WHEN `X` < 0 THEN 1 END) AS DECIMAL(18,0)) AS `R` FROM `INPUT`"
    )
    program: Row = {"sql": target}
    assert (
        count_program(column=column, query=query, program=program) == test_case.expected_operation
    )
    changed: Row = {**query, "setup": [setup.replace("-1", "1")]}
    assert count_program(column=column, query=changed, program=program) is None
    sql: str = target.replace(test_case.before, test_case.after)
    assert count_program(column=column, query=query, program={"sql": sql}) is None

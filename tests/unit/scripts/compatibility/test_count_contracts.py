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
    result: Row = {"type_name": "FIXED", "precision": 18, "scale": 0}
    assert count_program(column=column, query=query, program=program, result=result) == (
        test_case.expected_operation,
        True,
    )
    changed: Row = {**query, "setup": [setup.replace("-1", "1")]}
    assert count_program(column=column, query=changed, program=program, result=result) is None
    sql: str = target.replace(test_case.before, test_case.after)
    assert count_program(column=column, query=query, program={"sql": sql}, result=result) is None


@pytest.mark.parametrize(
    "test_case",
    (
        CountTestCase("rounding", "DIV 2", "DIV 3", "NUMBER(12,2).null.percent"),
        CountTestCase("denominator", "COUNT(*)", "COUNT(`X`)", "NUMBER(12,2).null.percent"),
        CountTestCase("unit", "0.0001", "0.001", "NUMBER(12,2).null.percent"),
    ),
    ids=lambda case: case.description,
)
def test_given_null_percentage_when_formula_changes_then_require_another_proof(
    test_case: CountTestCase,
) -> None:
    column: Row = {"type": "NUMBER(12,2)", "cells": ["NULL"]}
    body: str = 'SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", CAST(NULL AS DECIMAL(12,2)) AS "X"'
    query: Row = {
        "setup": [f'CREATE TEMPORARY TABLE "ORDERS" AS {body}'],
        "sql": (
            f'WITH "INPUT" AS ({body}) SELECT (SELECT CAST(CAST(((CAST(COUNT(CASE WHEN v IS NULL '
            "THEN 1 END) AS HUGEINT) * 1000000 + COUNT(*) // 2) // NULLIF(COUNT(*), 0)) "
            'AS DECIMAL(12,0)) * 0.0001 AS DECIMAL(27,6)) FROM (SELECT "ORDERS"."X" AS "X" '
            'FROM "ORDERS") AS metric_input(v)) AS "R"'
        ),
    }
    target: str = (
        "WITH `INPUT` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `ORDINAL`, "
        "CAST(NULL AS DECIMAL(12,2)) AS `X`) SELECT CAST(CAST((CAST(COUNT(CASE WHEN `X` IS NULL "
        "THEN 1 END) AS DECIMAL(20,0)) * 1000000 + (COUNT(*) DIV 2)) DIV NULLIF(COUNT(*), 0) "
        "AS DECIMAL(12,0)) * 0.0001 AS DECIMAL(27,6)) AS `R` FROM `INPUT`"
    )
    result: Row = {"type_name": "FIXED", "precision": 27, "scale": 6}
    assert count_program(column=column, query=query, program={"sql": target}, result=result) == (
        test_case.expected_operation,
        True,
    )
    changed: Row = {"sql": target.replace(test_case.before, test_case.after)}
    assert count_program(column=column, query=query, program=changed, result=result) is None
    assert (
        count_program(
            column=column, query=query, program={"sql": target}, result={**result, "precision": 22}
        )
        is None
    )

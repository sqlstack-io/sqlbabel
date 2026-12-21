"""Finite text predicates must preserve case folding, NULLs and the exact input set."""

import duckdb
import pytest

from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from scripts.constructs._helpers.text_predicates import select_witnesses, text_program
from tests.unit.scripts.compatibility._test_types import CountTestCase, ReviewTestCase


@pytest.mark.parametrize(
    "test_case",
    (
        CountTestCase("wrong member", "IN ('b')", "IN ('a')", "count.upper(v).exclude"),
        CountTestCase("null match", "THEN 1 END", "THEN 1 ELSE 0 END", "count.upper(v).exclude"),
        CountTestCase("empty set", "`X` IN ('b')", "FALSE", "count.upper(v).exclude"),
        CountTestCase("wrong scale", "18,0", "18,1", "count.upper(v).exclude"),
    ),
    ids=lambda case: case.description,
)
def test_given_folded_text_when_membership_changes_then_reject_the_prediction(
    test_case: CountTestCase,
) -> None:
    cells: list[str] = ["'a'", "'b'", "NULL"]
    body: str = (
        'SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", \'a\' AS "X" '
        "UNION ALL SELECT CAST(2 AS DECIMAL(1,0)), 'b' "
        "UNION ALL SELECT CAST(3 AS DECIMAL(1,0)), CAST(NULL AS VARCHAR)"
    )
    query: Row = {
        "setup": [f'CREATE TEMPORARY TABLE "ITEMS" AS {body}'],
        "sql": (
            f'WITH "INPUT" AS ({body}) SELECT (SELECT CAST(COUNT(CASE WHEN NOT '
            "regexp_full_match(upper(v), 'A') THEN 1 END) AS DECIMAL(18,0)) "
            'FROM (SELECT "ITEMS"."X" AS "X" FROM "ITEMS") AS metric_input(v)) AS "R"'
        ),
    }
    result: Row = {"name": "R", "type_name": "FIXED", "precision": 18, "scale": 0}
    sql: str = (
        "WITH `INPUT` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `ORDINAL`, 'a' AS `X` "
        "UNION ALL SELECT CAST(CAST('2' AS INT) AS DECIMAL(1,0)) AS `ORDINAL`, 'b' AS `X` "
        "UNION ALL SELECT CAST(CAST('3' AS INT) AS DECIMAL(1,0)) AS `ORDINAL`, "
        "CAST(NULL AS STRING) AS `X`) SELECT CAST(COUNT(CASE WHEN `X` IN ('b') THEN 1 END) "
        "AS DECIMAL(18,0)) AS `R` FROM `INPUT`"
    )
    with duckdb.connect(config={"enable_external_access": False}) as connection:
        assert text_program(
            connection=connection, cells=cells, query=query, result=result, sql=sql
        ) == {
            "operation": test_case.expected_operation,
            "size": 3,
            "members": 1,
            "null": True,
        }
        changed: str = sql.replace(test_case.before, test_case.after)
        assert (
            text_program(
                connection=connection, cells=cells, query=query, result=result, sql=changed
            )
            is None
        )
        query["sql"] = query["sql"].replace("upper(v)", "v")
        assert (
            text_program(connection=connection, cells=cells, query=query, result=result, sql=sql)
            is None
        )


@pytest.mark.parametrize(
    "test_case",
    (
        ReviewTestCase("missing null", "null", "ordinary", "incomplete text predicate controls"),
        ReviewTestCase("missing empty", "empty", "ordinary", "incomplete text predicate controls"),
    ),
    ids=lambda case: case.description,
)
def test_given_shared_sql_when_selecting_witnesses_then_keep_duplicates_out_of_holdouts(
    test_case: ReviewTestCase,
) -> None:
    records: Row = {}
    for key, members in (("ordinary", 1), ("null", 1), ("empty", 0), ("large", 3), ("other", 2)):
        records[key] = {
            "operation": "count",
            "writer_sql": key,
            "members": members,
            "size": 4,
            "null": key == "null",
        }
    records["copy"] = records["large"].copy()
    assert select_witnesses(records) == {"distinct_sql": 5, "witness_sql": 4, "held_out_sql": 1}
    assert records["large"]["probe"] == records["copy"]["probe"] == ("boundary",)
    assert not records["other"]["probe"]
    records[test_case.original] = records[test_case.replacement].copy()
    with pytest.raises(InputMismatch, match=test_case.expected_message):
        select_witnesses(records)

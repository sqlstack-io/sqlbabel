"""One-element arrays whose undefined-element raise cannot fire on a literal element."""

import pytest

from scripts.compatibility._helpers.route_rows import closed_sites
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import RouteVectorTestCase

SITE: str = "0123456789ab"


SINGLE: str = (
    "list_transform([[CAST({element} AS JSON)]], lambda a: (CASE WHEN "
    "len(list_filter(a, lambda e: e IS NULL)) > 0 THEN CAST(CAST(CAST("
    f"'json_fidelity#{SITE}: an array element Snowflake keeps as undefined' AS INTEGER) "
    'AS "NULL") AS JSON) ELSE CAST(to_json(a) AS JSON) END))[1]'
)


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("text literal", "to_json('x')", (SITE,)),
        RouteVectorTestCase("quoted text literal", "to_json('it''s')", (SITE,)),
        RouteVectorTestCase(
            "whole literal", "json(CAST(CAST(-7 AS DECIMAL(1,0)) AS VARCHAR))", (SITE,)
        ),
        RouteVectorTestCase("column", 'to_json("INPUT"."T")', ()),
        RouteVectorTestCase("null literal", "to_json(NULL)", ()),
        RouteVectorTestCase("computed text", 'to_json(\'a\' || "INPUT"."T")', ()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_one_element_array_when_closing_sites_then_close_only_literal_elements(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = f'SELECT {SINGLE.format(element=test_case.value)} AS "R" FROM "INPUT"'
    row: Row = {"conversion": {"sql": sql, "setup": []}}
    program: Row = {"sql": "SELECT 1"}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)
    row["conversion"]["sql"] = (
        f"SELECT {SINGLE.format(element=test_case.value)}, {SINGLE.format(element='to_json("INPUT"."T")')}"
    )
    assert not closed_sites(row=row, program=program, observed="rows")

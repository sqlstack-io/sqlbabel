"""CHECK_JSON read raises close only over a closed text column the writer maps text by text."""

import pytest

from scripts.compatibility._helpers.compose import checked_json_sites
from scripts.compatibility.constants import CLOSED_TEXT_ELSE
from tests.unit.scripts.compatibility._test_types import RouteVectorTestCase

SITE: str = "0123456789ab"
CHECK: str = (
    "list_transform([<text>], lambda src: CASE\n"
    "                    WHEN src IS NULL OR regexp_full_match(src, '\\s*') THEN NULL\n"
    "                    WHEN regexp_full_match(src, '\\s*\\[(\\s*-?[0-9]+\\s*,)+\\s*\\]\\s*') "
    "THEN NULL\n"
    '                    WHEN regexp_full_match(src, \'\\s*\\{\\s*"[^"\\\\]*"\\s*:\\s*\\}\\s*\') '
    "THEN TRUE\n"
    f"                    WHEN sqlbabel.json_checked_v7('#{SITE}', CAST(src AS VARCHAR), true, "
    "CAST([] AS VARCHAR[]), ['$']) IS NULL THEN TRUE END)[1]"
)
INPUT: str = 'WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", \'[1\' AS "A") '
TARGET: str = f"SELECT (CASE WHEN `A` = '[1' THEN TRUE {CLOSED_TEXT_ELSE}BOOLEAN) END IS NULL)"


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("closed column", '"INPUT"."A"', (SITE,)),
        RouteVectorTestCase(
            "closed column read as VARIANT text",
            f'sqlbabel.variant_text_v2(\'#{SITE}\', to_json("INPUT"."A"))',
            (SITE,),
        ),
        RouteVectorTestCase("computed text", 'lower("INPUT"."A")', ()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_closed_check_when_closing_sites_then_close_only_its_read(
    test_case: RouteVectorTestCase,
) -> None:
    check: str = CHECK.replace("<text>", test_case.value)
    sql: str = f'{INPUT}SELECT ({check} IS NULL) AS "OK" FROM "INPUT"'
    strict: str = sql.replace("true, CAST([]", "false, CAST([]")
    assert checked_json_sites(sql=sql, target=TARGET) == set(test_case.expected_sites)
    assert not checked_json_sites(sql=strict, target=TARGET)
    assert not checked_json_sites(sql=sql, target=TARGET.replace(CLOSED_TEXT_ELSE, "ELSE "))
    assert not checked_json_sites(sql=f"{sql} UNION ALL SELECT '#{SITE}'", target=TARGET)

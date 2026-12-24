"""IP address guards close only for the rows a fixture or literal actually holds."""

import pytest

from scripts.compatibility._helpers.compose import address_sites
from tests.unit.scripts.compatibility._test_types import RouteVectorTestCase

PREFIX: str = "0123456789ab"
ADDRESS: str = "fedcba987654"
OCTETS: str = r"(0|[1-9][0-9]?|1[0-9]{2}|2[0-4][0-9]|25[0-5])(\.(0|[1-9][0-9]?|1[0-9]{2}|2[0-4][0-9]|25[0-5])){3}"
TRUNCATED: str = (
    "CAST(CAST('sqlbabel:937#0123456789ab: Invalid IPADDRESS_TRUNC prefix' AS INTEGER) AS \"NULL\")"
)
INVALID: str = (
    "CAST(CAST('sqlbabel:260026#fedcba987654: Invalid IPADDRESS' AS INTEGER) AS \"NULL\")"
)
FORMULA: str = (
    "list_transform([row(lower(<address>), <prefix>)], lambda p: list_transform([p[1]], "
    "lambda s: CASE WHEN s IS NULL OR p[2] IS NULL THEN NULL WHEN regexp_full_match(s, "
    f"'{OCTETS}') THEN CASE WHEN p[2] NOT BETWEEN 0 AND 32 THEN {TRUNCATED} ELSE s END ELSE "
    f"list_transform([regexp_replace(s, ':{OCTETS}$', ':0:0')], lambda h: CASE WHEN "
    "regexp_full_match(h, '[0-9a-f]{1,4}(:[0-9a-f]{1,4}){7}') OR (regexp_full_match(h,"
    "'([0-9a-f]{1,4}(:[0-9a-f]{1,4})*)?::([0-9a-f]{1,4}(:[0-9a-f]{1,4})*)?') AND "
    "len(regexp_extract_all(h,'[0-9a-f]+')) < 8) THEN CASE WHEN p[2] NOT BETWEEN 0 AND 128 "
    f"THEN {TRUNCATED} ELSE h END ELSE {INVALID} END)[1] END)[1])[1]"
)
COLUMNS: str = FORMULA.replace("<address>", '"INPUT"."V"').replace("<prefix>", '"INPUT"."K"')
ROW: str = """'{}' AS "V", CAST({} AS DECIMAL(38,0)) AS "K\""""
NEXT: str = " UNION ALL SELECT CAST(2 AS DECIMAL(1,0)), 'abc', CAST(8 AS DECIMAL(38,0))"


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("v4 within its bound", ROW.format("10.0.0.9", 17), (PREFIX, ADDRESS)),
        RouteVectorTestCase(
            "v6 past the v4 bound", ROW.format("2001:DB8::1", 48), (PREFIX, ADDRESS)
        ),
        RouteVectorTestCase("v4 past its bound", ROW.format("10.0.0.9", 48), (ADDRESS,)),
        RouteVectorTestCase("a negative prefix", ROW.format("10.0.0.9", -1), (ADDRESS,)),
        RouteVectorTestCase(
            "v4 text mapped into v6", ROW.format("::ffff:10.0.0.9", 8), (PREFIX, ADDRESS)
        ),
        RouteVectorTestCase("a network, not an address", ROW.format("192.0.2.0/24", 24), (PREFIX,)),
        RouteVectorTestCase("a later invalid row", ROW.format("10.0.0.9", 8) + NEXT, (PREFIX,)),
        RouteVectorTestCase(
            "a NULL text skips both",
            'CAST(NULL AS VARCHAR) AS "V", CAST(200 AS DECIMAL(38,0)) AS "K"',
            (PREFIX, ADDRESS),
        ),
        RouteVectorTestCase(
            "a computed text", """upper('10.0.0.9') AS "V", CAST(8 AS DECIMAL(38,0)) AS "K\"""", ()
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_address_inputs_when_closing_sites_then_follow_each_row_through_its_family(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        f'WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", {test_case.value}) '
        f'SELECT {COLUMNS} AS "R" FROM "INPUT"'
    )
    assert address_sites(sql) == set(test_case.expected_sites)
    assert ADDRESS not in address_sites(sql.replace(' AS "R"', f", '#{ADDRESS}:' AS \"R\""))


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("a v6 literal", "'2001:db8::1'|128", (PREFIX, ADDRESS)),
        RouteVectorTestCase("a v6 prefix past 128", "'2001:db8::1'|129", (ADDRESS,)),
        RouteVectorTestCase("an octet past 255", "'10.0.0.300'|8", (PREFIX,)),
    ),
    ids=lambda case: case.description,
)
def test_given_literal_addresses_when_closing_sites_then_read_the_literal_and_its_prefix(
    test_case: RouteVectorTestCase,
) -> None:
    address, prefix = test_case.value.split("|")
    sql: str = 'SELECT {} AS "R"'.format(
        FORMULA.replace("<address>", address).replace("<prefix>", prefix)
    )
    assert address_sites(sql) == set(test_case.expected_sites)

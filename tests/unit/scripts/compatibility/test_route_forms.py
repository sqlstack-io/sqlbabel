"""A row observation, a rejection and an empty result are different witnesses."""

import json
from pathlib import Path

import duckdb
import pyarrow as pa
import pytest

from scripts.compatibility._helpers import inputs
from scripts.compatibility._helpers.compose import (
    _array_output_site,
    _guard_gap,
    _notice_retirements,
    _observed_trigger,
    _policy_gap,
    _replay_inputs,
    _reviews,
    _stepped_guards,
    bind_metrics,
    difference_key,
    disclosed,
    precision_warning,
    retirement_key,
    reviewed_warning,
)
from scripts.compatibility._helpers.receipts import control_receipt, digest, fingerprint
from scripts.compatibility._helpers.route_forms import (
    catalogue_step,
    credit,
    route_forms,
    scripted,
    uncovered_cast,
)
from scripts.compatibility._helpers.route_rows import (
    _cell,
    _same_engine_or_replayed,
    _snapshot,
    _text_parse_sites,
    closed_sites,
    compare_rows,
    same_rows,
)
from scripts.compatibility._helpers.writers import setup_link
from scripts.compatibility.constants import (
    BIGQUERY,
    CLICKHOUSE,
    ROUTE_PROFILES,
    SORTED_KEYS_HEAD,
    SORTED_KEYS_TAIL,
    SUPPLEMENT,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import (
    CastSiteTestCase,
    CatalogueStepTestCase,
    ClickhouseNanTestCase,
    MetricPairTestCase,
    PrecisionWarningTestCase,
    RouteArrayTestCase,
    RouteCellRefusalTestCase,
    RouteCellTestCase,
    RouteCreditTestCase,
    RouteDifferenceTestCase,
    RouteErroredSiteTestCase,
    RouteErrorTestCase,
    RouteFormTestCase,
    RouteGuardTestCase,
    RouteMapSchemaTestCase,
    RouteObservationTestCase,
    RouteOrderTestCase,
    RouteOutputSiteTestCase,
    RoutePairTestCase,
    RoutePolicyTestCase,
    RouteQuotientTestCase,
    RouteRaiseTestCase,
    RouteReplayTestCase,
    RouteRetirementTestCase,
    RouteShapeTestCase,
    RouteSnapshotTestCase,
    RouteSortedKeysTestCase,
    RouteSourceTestCase,
    RouteSteppedGuardTestCase,
    RouteStepTestCase,
    RouteTriggerTestCase,
    RouteVectorTestCase,
    ScriptedTestCase,
    TemporalObservationTestCase,
)

ENTRIES: str = '[{"key":"a","value":1},{"key":"b","value":null}]'
SITE: str = "0123456789ab"
KEY_ORDER: str = "object key order is unproved"
WHOLE: str = "CAST(CAST({} AS DECIMAL(1,0)) AS DECIMAL(38,0))"
TWO: str = "CAST('02' AS DECIMAL(38,0))"


@pytest.mark.parametrize(
    "test_case",
    (
        RouteQuotientTestCase("population", 1, "{n}", ("0123456789ab",)),
        RouteQuotientTestCase("sample", 2, "({n} - 1)", ("0123456789ab",)),
        RouteQuotientTestCase("singleton divides by zero", 1, "({n} - 1)", ()),
        RouteQuotientTestCase("other nullable column", 2, '(count("t"."y") - 1)', ()),
    ),
    ids=lambda case: case.description,
)
def test_given_variance_when_proving_divisor_then_require_the_same_guarded_count(
    test_case: RouteQuotientTestCase,
) -> None:
    count: str = 'count("t"."x")'
    sql: str = (
        f"SELECT (CASE WHEN {count} < {test_case.minimum} THEN NULL ELSE CAST(CAST("
        "sqlbabel.decimal_quotient_v2('#0123456789ab', CAST(1 AS HUGEINT), "
        f"CAST(CAST({count} * {test_case.factor.format(n=count)} AS DECIMAL(38,0)) AS HUGEINT), "
        '6, true) AS DECIMAL(38,0)) * 0.000001 AS DECIMAL(38,6)) END) FROM "t"'
    )
    row: Row = {"conversion": {"sql": sql, "setup": ["registered"]}}
    program: Row = {"sql": "SELECT x", "registered_setup": ["registered"]}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("safe fold", "Été", ("0123456789ab",)),
        RouteVectorTestCase("guarded character", "İ", ()),
        RouteVectorTestCase("sharp s", "ß", ()),
        RouteVectorTestCase("computed input", "a' || 'b", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_folded_text_when_closing_sites_then_require_safe_literal_rows(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        'WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '
        f"'{test_case.value}' AS \"A\", 'a%' AS \"P\") "
        'SELECT lower(list_transform(["INPUT"."A"], lambda folded: '
        "CASE WHEN regexp_matches(folded, '[İ]') THEN CAST(CAST(CAST('case_folding#0123456789ab: "
        "case-insensitive text holding a letter whose folding no recording shows' AS INTEGER) "
        "AS \"NULL\") AS VARCHAR) ELSE folded END)[1]) LIKE 'a%' "
        'FROM "INPUT" ORDER BY "INPUT"."ORDINAL" ASC NULLS LAST'
    )
    program: Row = {"sql": "SELECT `A` LIKE 'a%' FROM `INPUT`"}
    row: Row = {"conversion": {"sql": sql, "setup": []}}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)
    row["conversion"]["sql"] = sql.replace(' FROM "INPUT"', ", '#0123456789ab' FROM \"INPUT\"")
    assert not closed_sites(row=row, program=program, observed="rows")


TEXT: tuple[str, str] = ("V", 'upper("INPUT"."V")')
BINARY: tuple[str, str] = ("B", 'hex("INPUT"."B")')


@pytest.mark.parametrize(
    "test_case",
    (
        RouteShapeTestCase(
            "canonical text", "'SRID=4326;POINT(10 -20)'", *TEXT, "100255", ("0123456789ab",)
        ),
        RouteShapeTestCase("foreign reference", "'SRID=3857;POINT(10 20)'", *TEXT, "100255", ()),
        RouteShapeTestCase("fractional coordinate", "'POINT(1.5 2)'", *TEXT, "100255", ()),
        RouteShapeTestCase("lower case", "'point(1 2)'", *TEXT, "100255", ()),
        RouteShapeTestCase(
            "checked binary point",
            "unhex(list_transform(['0101000020E610000000000000000024400000000000003440'], "
            "lambda src: CASE WHEN src IS NOT NULL THEN coalesce(CASE WHEN "
            "regexp_full_match(src, '(?:[0-9A-Fa-f]{2})*') THEN upper(src) END, "
            "CAST(CAST(CAST('sqlbabel:100115#fedcba987654: The following string is not a legal "
            'hex-encoded value\' AS INTEGER) AS "NULL") AS VARCHAR)) END)[1])',
            *BINARY,
            "100254",
            ("0123456789ab", "fedcba987654"),
        ),
        RouteShapeTestCase("truncated point", "'0101000000'", *TEXT, "100254", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_geography_literals_when_closing_sites_then_require_parsable_shapes(
    test_case: RouteShapeTestCase,
) -> None:
    sql: str = (
        'WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '
        f'{test_case.cell} AS "{test_case.column}") SELECT (list_transform([{test_case.call}],'
        "lambda s: CASE WHEN s IS NULL THEN NULL ELSE list_transform([row(s,NULL)],"
        "lambda g: CASE WHEN g[1] IS NULL OR g[2] <> 4326 THEN CAST(CAST("
        f"'sqlbabel:{test_case.code}#0123456789ab: Error parsing geometry input' AS INTEGER) "
        'AS "NULL") ELSE g END)[1] END)[1]) AS "R" FROM "INPUT"'
    )
    program: Row = {"sql": "WITH `INPUT` AS (SELECT 1) SELECT CASE `V` END"}
    row: Row = {"conversion": {"sql": sql, "setup": []}}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)
    assert not closed_sites(row=row, program=program, observed="empty")


@pytest.mark.parametrize(
    "test_case",
    (
        RoutePairTestCase(
            "one shared reference",
            "'POINT(10 5)'",
            "coalesce(g[2],0)",
            ("0123456789ab", "fedcba987654"),
        ),
        RoutePairTestCase(
            "a foreign reference may differ", "'POINT(10 5)'", "3857", ("0123456789ab",)
        ),
        RoutePairTestCase(
            "a fractional coordinate may not parse", "'POINT(1.5 5)'", "coalesce(g[2],0)", ()
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_two_shape_columns_when_closing_sites_then_require_parsable_operands_and_one_reference(
    test_case: RoutePairTestCase,
) -> None:
    def shape(column: str, srid: str) -> str:
        return (
            f'list_transform([list_transform(["INPUT"."{column}"], lambda raw: raw)[1]],lambda s: '
            "list_transform([row(s,NULL)],lambda g: CASE WHEN g[1] IS NULL THEN CAST(CAST("
            "'sqlbabel:100256#0123456789ab: Error parsing geometry input' AS INTEGER) AS \"NULL\") "
            f"ELSE struct_pack(wkt := g[1], srid := {srid}) END)[1])[1]"
        )

    sql: str = (
        'WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '
        "'POLYGON((0 0,10 0,10 10,0 10,0 0))' AS \"V\", 'POINT(5 5)' AS \"W\" UNION ALL "
        f"SELECT CAST(2 AS DECIMAL(1,0)), 'POLYGON((0 0,10 0,10 10,0 10,0 0))', {test_case.point}) "
        f"SELECT list_transform([row({shape('V', 'coalesce(g[2],0)')},{shape('W', test_case.reference)})], "
        "lambda pair: CASE WHEN pair[1]['srid'] <> pair[2]['srid'] THEN CAST(CAST("
        '\'sqlbabel:100388#fedcba987654: Incompatible SRID\' AS INTEGER) AS "NULL") END)[1] AS "R" '
        'FROM "INPUT" ORDER BY "INPUT"."ORDINAL" ASC NULLS LAST'
    )
    program: Row = {"sql": "WITH `INPUT` AS (SELECT 1) SELECT CASE `V` END"}
    row: Row = {"conversion": {"sql": sql, "setup": []}}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)
    assert closed_sites(row=row, program=program, observed="matching_error") == set(
        test_case.expected_sites
    )
    assert not closed_sites(row=row, program=program, observed="empty")


@pytest.mark.parametrize(
    "test_case",
    (
        RoutePairTestCase(
            "points have one vertex each",
            "'POINT(0 0)'",
            "4326",
            ("0123456789ab", "00000000000d", "0000000000a1"),
        ),
        RoutePairTestCase(
            "a line has several vertices",
            "'LINESTRING(0 0,1 1)'",
            "4326",
            ("0123456789ab", "00000000000d"),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_point_measures_when_closing_sites_then_require_single_vertices_and_a_literal_divisor(
    test_case: RoutePairTestCase,
) -> None:
    def shape(column: str) -> str:
        return (
            f'list_transform([list_transform(["INPUT"."{column}"], lambda raw: raw)[1]],lambda s: '
            "list_transform([row(s,NULL)],lambda g: CASE WHEN g[1] IS NULL THEN CAST(CAST("
            "'sqlbabel:100256#0123456789ab: Error parsing geometry input' AS INTEGER) AS \"NULL\") "
            f"ELSE struct_pack(wkt := g[1], srid := {test_case.reference}) END)[1])[1]"
        )

    sql: str = (
        'WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '
        f'{test_case.point} AS "V", \'POINT(0 1)\' AS "W") '
        "SELECT (CASE WHEN CAST(CAST(1000 AS DECIMAL(4,0)) AS DOUBLE) = 0 THEN CAST(CAST("
        "'sqlbabel:100051#00000000000d: Division by zero' AS INTEGER) AS \"NULL\") ELSE "
        f"list_transform([row({shape('V')},{shape('W')})], lambda pair: CASE WHEN "
        "len(p)<>1 OR len(q)<>1 THEN CAST(CAST('sqlbabel:100344#0000000000a1: Expected two "
        'points\' AS INTEGER) AS "NULL") END)[1] / 1000 END) AS "KM" FROM "INPUT"'
    )
    program: Row = {"sql": "WITH `INPUT` AS (SELECT 1) SELECT CASE `V` END"}
    row: Row = {"conversion": {"sql": sql, "setup": []}}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("padded text", "Sks=", ("0123456789ab",)),
        RouteVectorTestCase("unpadded text", "Sks", ()),
        RouteVectorTestCase("text outside the alphabet", "S*s=", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_base64_literal_when_closing_sites_then_require_the_reader_pattern(
    test_case: RouteVectorTestCase,
) -> None:
    def decode(text: str) -> str:
        return (
            f"unhex(list_transform(['{text}'], lambda src: CASE WHEN src IS NOT NULL THEN coalesce("
            "list_transform([replace(src, chr(10), '')], lambda base64_text: CASE WHEN "
            "regexp_full_match(base64_text, '(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|"
            "[A-Za-z0-9+/]{3}=)?') THEN hex(from_base64(base64_text)) END)[1], CAST(CAST(CAST("
            "'sqlbabel:100114#0123456789ab: The following string is not a legal base64-encoded "
            'value\' AS INTEGER) AS "NULL") AS VARCHAR)) END)[1])'
        )

    sql: str = f'SELECT {decode(test_case.value)} AS "B64"'
    row: Row = {"conversion": {"sql": sql, "setup": []}}
    program: Row = {"sql": "SELECT 1"}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)
    row["conversion"]["sql"] = f'SELECT {decode(test_case.value)}, {decode("Sks")} AS "B64"'
    assert not closed_sites(row=row, program=program, observed="rows")


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("shape alone", "", ("0123456789ab",)),
        RouteVectorTestCase(
            "a null target reference", ', CAST(NULL AS DECIMAL(38,0)) AS "K"', ("0123456789ab",)
        ),
        RouteVectorTestCase("a known target reference", ', CAST(5 AS DECIMAL(1,0)) AS "K"', ()),
        RouteVectorTestCase("a second text column", ", 'POINT(0 1)' AS \"K\"", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_trailing_column_when_closing_shape_sites_then_allow_only_a_null_number(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        'WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '
        f"'POINT(1 0)' AS \"V\"{test_case.value}) SELECT (list_transform(["
        'list_transform(["INPUT"."V"], lambda raw: IF(regexp_matches(raw, \'^x\'), raw, '
        "upper(raw)))[1]],lambda s: CASE WHEN s IS NULL THEN CAST(CAST("
        "'sqlbabel:100256#0123456789ab: Error parsing geometry input' AS INTEGER) AS \"NULL\") "
        'END)[1] IS NULL) AS "N" FROM "INPUT"'
    )
    program: Row = {"sql": "WITH `INPUT` AS (SELECT 1) SELECT CASE `V` END"}
    row: Row = {"conversion": {"sql": sql, "setup": []}}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("half units", "-999.5", ("0123456789ab", "fedcba987654")),
        RouteVectorTestCase("quarter units", "1.25", ()),
        RouteVectorTestCase("outside bound", "1000", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_text_moments_when_closing_sites_then_require_exact_inputs_and_both_sums(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        'WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '
        f"'{test_case.value}' AS \"X\") "
        'SELECT CASE WHEN "INPUT"."X" IS NULL THEN NULL ELSE '
        "'sqlbabel:100038#0123456789ab:' END, 'float_sum_order#fedcba987654:', "
        "'float_sum_order#fedcba987654:' FROM \"INPUT\""
    )
    program: Row = {"sql": "SELECT SUM(CAST(`X` AS DOUBLE) * CAST(`X` AS DOUBLE)) FROM `INPUT`"}
    row: Row = {"conversion": {"sql": sql, "setup": []}}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)
    row["conversion"]["sql"] = sql.replace("fedcba987654", "111111111111", 1)
    assert not closed_sites(row=row, program=program, observed="rows")


@pytest.mark.parametrize(
    "test_case",
    (
        RouteSourceTestCase("first match", "first", "first"),
        RouteSourceTestCase("later match", "second", "second"),
        RouteSourceTestCase("unmatched source stays different", "other", "first"),
    ),
    ids=lambda case: case.description,
)
def test_given_identical_translations_when_replaying_then_select_the_original_source(
    test_case: RouteSourceTestCase,
) -> None:
    row: Row = {"hash": test_case.source, "conversion": {"setup": [], "sql": "SELECT 1"}}
    link: Row = {
        "state": "unproved",
        "program": {"sql": "SELECT 1", "profile": "test", "setup": []},
    }
    key: str = digest(b"SELECT 1")
    probes: list[Row] = [
        {"ordinary": {"source": source, "columns": []}} for source in ("first", "second")
    ]
    with duckdb.connect() as connection:
        _, _, result = _replay_inputs(
            connection=connection,
            row=row,
            link=link,
            controls={("test", key, key): probes},
            observations_by_sql={},
        )
        _, _, direct = _replay_inputs(
            connection=connection,
            row={**row, "mode": "default", "ref": "case"},
            link={**link, "state": "direct_only"},
            controls={("test", key, key): probes},
            observations_by_sql={("default", "case", key): {"hash": test_case.source}},
        )
    assert result is not None and result["hash"] == test_case.expected_source
    assert direct is not None and direct["hash"] == test_case.source


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("half units", "[0,2,-1.5]", ("0123456789ab",)),
        RouteVectorTestCase("zero norm", "[0,0,0]", ()),
        RouteVectorTestCase("wrong width", "[1,2]", ()),
        RouteVectorTestCase("fraction", "[1,2,0.1]", ()),
        RouteVectorTestCase("boolean", "[1,2,true]", ()),
        RouteVectorTestCase("large", "[1,2,65537]", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_filtered_input_when_proving_vector_guards_then_check_every_row(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        'WITH "INPUT" AS (SELECT \'[1,2,3]\' AS "A" UNION ALL '
        f"SELECT '{test_case.value}') SELECT sqlbabel.json_checked_v7('#0123456789ab', "
        """CAST("INPUT"."A" AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$']), """
        "CASE WHEN json_array_length(a) = 3 AND x THEN 'VECTOR requires the declared number' "
        "ELSE 'VECTOR_NORMALIZE requires a nonzero norm' END FROM \"INPUT\" WHERE x"
    )
    row: Row = {"conversion": {"sql": sql, "setup": ["registered"]}}
    program: Row = {"sql": "SELECT x", "registered_setup": ["registered"]}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("nested object", '{"a":{"b":1}}', ("0123456789ab",)),
        RouteVectorTestCase("duplicate keys", '{"a":1,"a":2}', ()),
        RouteVectorTestCase("unknown order", '{"b":1,"a":2}', ()),
        RouteVectorTestCase("invalid document", "[", ()),
        RouteVectorTestCase("nonfinite", "1e400", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_json_projection_when_proving_guards_then_check_all_literal_rows(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        'WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", \'{}\' AS "A" '
        f"UNION ALL SELECT CAST(2 AS DECIMAL(1,0)), '{test_case.value}') SELECT "
        "json_type(sqlbabel.json_checked_v7('#0123456789ab', "
        """CAST("INPUT"."A" AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])) """
        'FROM "INPUT" ORDER BY "INPUT"."ORDINAL" ASC NULLS LAST'
    )
    row: Row = {"conversion": {"sql": sql, "setup": ["registered"]}}
    program: Row = {"sql": "SELECT x", "registered_setup": ["registered"]}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)

    row["conversion"]["sql"] = (
        'WITH "INPUT" AS (SELECT * REPLACE (CAST("ORDINAL" AS DECIMAL(1,0)) AS "ORDINAL") '
        'FROM (SELECT 1 AS "ORDINAL", \'{}\' AS "A" '
        f"UNION ALL SELECT 2, '{test_case.value}')) SELECT " + sql.split(") SELECT ")[-1]
    )
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("ordinary string", '"cat"', ("0123456789ab",)),
        RouteVectorTestCase("date in nested array", '["2024-02-29"]', ()),
        RouteVectorTestCase("broken JSON", "{", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_literal_kinds_when_proving_guards_then_exclude_possible_dates(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        'WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", json(\'[]\') AS "V" '
        f"UNION ALL SELECT CAST(2 AS DECIMAL(1,0)), json('{test_case.value}')) SELECT "
        'list_transform(["INPUT"."V"], lambda j: (CASE WHEN j IS NULL THEN NULL '
        "WHEN (json_type(j) = 'VARCHAR' AND regexp_full_match(json_extract_string(j, '$'), "
        "'[0-9]{4}-[0-9]{2}-[0-9]{2}( [0-9]{2}:[0-9]{2}:[0-9]{2}\\.[0-9]{3}( Z)?)?')) "
        "THEN CAST(CAST('variant_typed_values#0123456789ab: a string that may be a typed value "
        'in Snowflake\' AS INTEGER) AS "NULL") ELSE false END))[1] AS "R" '
        'FROM "INPUT" ORDER BY "INPUT"."ORDINAL" ASC NULLS LAST'
    )
    row: Row = {
        "conversion": {"sql": sql, "setup": []},
        "expected": {"columns": [{"type_name": "BOOLEAN"}]},
    }
    program: Row = {"sql": "SELECT CASE `V` WHEN '[]' THEN false END"}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)
    assert not closed_sites(row=row, program=program, observed="empty")


RAISE: str = (
    "CAST(CAST('sqlbabel:100410#0123456789ab: Invalid H3 resolution' AS INTEGER) AS \"NULL\")"
)
CELLS: str = (
    'list_transform(["INPUT"."C"],lambda c: CASE WHEN c IS NULL THEN NULL WHEN 1>2 THEN '
    "CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS \"NULL\") "
    "ELSE to_json(list_transform(h3_grid_disk(c,1),lambda i: lower(hex(i)))) END)[1]"
)


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("false literal comparison", "9>15", ("0123456789ab",)),
        RouteVectorTestCase("false first conjunct", "9=15 AND len(v)=10", ("0123456789ab",)),
        RouteVectorTestCase("true literal comparison", "16>15", ()),
        RouteVectorTestCase("disjunction may still fire", "9>15 AND x OR len(v)=10", ()),
        RouteVectorTestCase("column operand", "r>15", ()),
        RouteVectorTestCase("negated comparison", "NOT 9>15", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_literal_guard_conditions_when_closing_sites_then_only_false_ones_close(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        f"SELECT CASE WHEN r IS NULL THEN NULL WHEN {test_case.value} THEN {RAISE} ELSE r END"
    )
    row: Row = {"conversion": {"setup": [], "sql": sql}}
    assert closed_sites(row=row, program={"sql": ""}, observed="rows") == set(
        test_case.expected_sites
    )
    row["conversion"]["sql"] = sql + f", CASE WHEN r THEN {RAISE} END"
    assert not closed_sites(row=row, program={"sql": ""}, observed="rows")


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("weekday spelling", "  Thursday", ("0123456789ab",)),
        RouteVectorTestCase("unknown weekday", "xy", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_weekday_literal_when_closing_sites_then_require_a_recognized_name(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        'SELECT list_transform([struct_pack(d := "INPUT"."D", '
        f"w := lower(left(ltrim('{test_case.value}'), 2)))], lambda a: CASE WHEN a['d'] IS NULL OR "
        "a['w'] IS NULL THEN NULL ELSE a['d'] + CAST(1 + ((6 + (coalesce(list_position("
        "['mo','tu','we','th','fr','sa','su'], a['w']), CAST(CAST('sqlbabel:100059#0123456789ab: "
        "Weekday is not recognized' AS INTEGER) AS \"NULL\")) - isodow(a['d']))) % 7) AS INTEGER) "
        "END)[1]"
    )
    row: Row = {"conversion": {"setup": [], "sql": sql}}
    assert closed_sites(row=row, program={"sql": ""}, observed="rows") == set(
        test_case.expected_sites
    )
    row["conversion"]["sql"] = sql.replace("a['w']), ", "a['d']), ")
    assert not closed_sites(row=row, program={"sql": ""}, observed="rows")


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("radius literal", "CAST(2 AS DECIMAL(1,0))", ("0123456789ab",)),
        RouteVectorTestCase("negative radius", "(-CAST(1 AS DECIMAL(1,0)))", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_radius_literal_when_closing_sites_then_require_a_nonnegative_value(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        f'SELECT list_transform([["INPUT"."C",{test_case.value}]],lambda p: CASE WHEN p[1] IS NULL '
        "OR p[2] IS NULL THEN NULL WHEN p[2] <0 THEN CAST(CAST('sqlbabel:100412#0123456789ab: "
        'Negative H3 radius\' AS INTEGER) AS "NULL") ELSE to_json(h3_grid_disk(p[1],p[2])) END)[1]'
    )
    row: Row = {"conversion": {"setup": [], "sql": sql}}
    assert closed_sites(row=row, program={"sql": ""}, observed="rows") == set(
        test_case.expected_sites
    )
    row["conversion"]["sql"] = sql.replace("p[2] <0", "p[1] <0")
    assert not closed_sites(row=row, program={"sql": ""}, observed="rows")


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase(
            "a true update flag", "NOT true AND map_contains(m, k)", ("0123456789ab",)
        ),
        RouteVectorTestCase("a false update flag", "NOT false AND map_contains(m, k)", ()),
        RouteVectorTestCase("a later alternative", "NOT true AND a OR b", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_an_update_flag_when_closing_sites_then_only_a_set_flag_closes(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        f"SELECT CASE WHEN k IS NULL THEN NULL WHEN {test_case.value} THEN CAST(CAST(CAST("
        "'sqlbabel:100103#0123456789ab: Duplicate field key' AS INTEGER) AS \"NULL\") "
        "AS MAP(VARCHAR, DECIMAL(38,0))) ELSE m END"
    )
    row: Row = {"conversion": {"setup": [], "sql": sql}}
    assert closed_sites(row=row, program={"sql": ""}, observed="rows") == set(
        test_case.expected_sites
    )


LITERAL_VALUE: str = "CAST(CAST(3 AS DECIMAL(1,0)) AS DECIMAL(38,0))"
HELD_VALUE: str = 'CAST("INPUT"."X" AS DECIMAL(38,0))'
MISSING_VALUE: str = 'CAST("INPUT"."Y" AS DECIMAL(38,0))'
LATER_ROW: str = " UNION ALL SELECT 2, CAST(NULL AS DECIMAL(38,0)), 'k'"
TEXT_PAIR: str = "'a';'b'"
WHOLE_PAIR: str = f"{WHOLE.format(5)};{WHOLE.format(6)}"


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase(
            "a new literal key and literal value",
            f"'c'|{LITERAL_VALUE}|false||{TEXT_PAIR}",
            ("1" * 12, "2" * 12),
        ),
        RouteVectorTestCase(
            "a present key, updated", f"'a'|{LITERAL_VALUE}|true||{TEXT_PAIR}", ("1" * 12, "2" * 12)
        ),
        RouteVectorTestCase(
            "a present key, not updated", f"'a'|{LITERAL_VALUE}|false||{TEXT_PAIR}", ("1" * 12,)
        ),
        RouteVectorTestCase(
            "a column key", f'"INPUT"."K"|{LITERAL_VALUE}|false||{TEXT_PAIR}', ("1" * 12,)
        ),
        RouteVectorTestCase(
            "a column value held in the row",
            f"'c'|{HELD_VALUE}|false||{TEXT_PAIR}",
            ("1" * 12, "2" * 12),
        ),
        RouteVectorTestCase(
            "a column value missing from the row",
            f"'c'|{MISSING_VALUE}|false||{TEXT_PAIR}",
            ("2" * 12,),
        ),
        RouteVectorTestCase(
            "a column value NULL in a later row",
            f"'c'|{HELD_VALUE}|false|{LATER_ROW}|{TEXT_PAIR}",
            ("2" * 12,),
        ),
        RouteVectorTestCase(
            "a text key into whole-number keys",
            f"'c'|{LITERAL_VALUE}|false||{WHOLE_PAIR}",
            ("1" * 12,),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_map_insert_when_closing_sites_then_require_a_value_and_an_unseen_or_set_key(
    test_case: RouteVectorTestCase,
) -> None:
    key, value, flag, later, keys = test_case.value.split("|")
    raised: str = "CAST(CAST(CAST('sqlbabel:{}#{}: {}' AS INTEGER) AS \"NULL\") AS MAP(VARCHAR, DECIMAL(38,0)))"
    duplicate: str = raised.format("100103", "2" * 12, "Duplicate field key")
    null_value: str = raised.format("220002", "1" * 12, "NULL value in non-nullable map")
    a, b = keys.split(";")
    built: str = (
        f"list_transform([list_filter([({a}, {WHOLE.format(1)}), "
        f"({b}, {WHOLE.format(2)})], lambda pair: pair[1] IS NOT NULL)], "
        "lambda pairs: CASE WHEN list_unique(list_transform(pairs, lambda pair: pair[1])) < len(pairs) "
        f"THEN {duplicate} ELSE map_from_entries(pairs) END)[1]"
    )
    sql: str = (
        'SELECT * REPLACE (x) FROM (WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '
        f'CAST(9 AS DECIMAL(38,0)) AS "X", \'k\' AS "K"{later}) SELECT to_json(list_transform([('
        f"{built}, {key}, {value})], lambda entry: CASE WHEN entry[2] IS NULL THEN NULL "
        f"WHEN entry[3] IS NULL THEN {null_value} "
        f"WHEN NOT {flag} AND map_contains(entry[1], entry[2]) THEN {duplicate} "
        'ELSE map_concat(entry[1], map([entry[2]], [entry[3]])) END)[1]) AS "R" FROM "INPUT")'
    )
    row: Row = {"conversion": {"setup": [], "sql": sql}}
    assert closed_sites(row=row, program={"sql": ""}, observed="rows") == set(
        test_case.expected_sites
    )


COLUMN_KEY: str = 'CAST("INPUT"."X" AS DECIMAL(38,0))'


@pytest.mark.parametrize(
    "test_case",
    (
        RouteSortedKeysTestCase(
            "text keys", "VARCHAR", "DECIMAL(38,0)", "('b', 1), ('a', 2)", ("a" * 12, "b" * 12)
        ),
        RouteSortedKeysTestCase(
            "one computed whole key",
            "DECIMAL(38,0)",
            "VARCHAR",
            f"({COLUMN_KEY}, 'a'), ({WHOLE.format(2)}, 'b')",
            ("a" * 12, "b" * 12),
        ),
        RouteSortedKeysTestCase(
            "two computed whole keys",
            "DECIMAL(38,0)",
            "VARCHAR",
            f"({COLUMN_KEY}, 'a'), ({COLUMN_KEY.replace('X', 'Y')}, 'b')",
            ("a" * 12,),
        ),
        RouteSortedKeysTestCase(
            "a literal no double holds",
            "DECIMAL(38,0)",
            "VARCHAR",
            f"({COLUMN_KEY}, 'a'), (CAST('9007199254740993' AS DECIMAL(38,0)), 'b')",
            ("a" * 12,),
        ),
        RouteSortedKeysTestCase(
            "another sort",
            "VARCHAR",
            "DECIMAL(38,0)",
            "('b', 1), ('a', 2)",
            (),
            sort="list_reverse_sort(k)",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_sorted_map_keys_when_closing_sites_then_require_an_unambiguous_order(
    test_case: RouteSortedKeysTestCase,
) -> None:
    built: str = (
        f"list_transform([list_filter([{test_case.entries}], lambda pair: pair[1] IS NOT NULL)], "
        "lambda pairs: CASE WHEN list_unique(list_transform(pairs, lambda pair: pair[1])) < "
        "len(pairs) THEN CAST(CAST(CAST('sqlbabel:100103#cccccccccccc: Duplicate field key' AS "
        f'INTEGER) AS "NULL") AS MAP({test_case.key_type}, {test_case.value_type})) ELSE map_from_entries(pairs) '
        "END)[1]"
    )
    tail: str = (
        SORTED_KEYS_TAIL.replace("#?", "#" + "a" * 12, 1)
        .replace("#?", "#" + "b" * 12, 1)
        .replace("list_sort(k)", test_case.sort)
    )
    sql: str = f'SELECT {SORTED_KEYS_HEAD}{built}{tail} AS "R" FROM "INPUT"'
    row: Row = {"conversion": {"setup": [], "sql": sql}}
    closed: set[str] = closed_sites(row=row, program={"sql": ""}, observed="rows")
    assert closed - {"c" * 12} == set(test_case.expected_sites)


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("distinct literal keys", "('a', 1), ('b', 2)", ("0123456789ab",)),
        RouteVectorTestCase("a repeated literal key", "('a', 1), ('a', 2)", ()),
        RouteVectorTestCase("a column key", '(\'a\', 1), ("INPUT"."K", 2)', ()),
        RouteVectorTestCase("a key needing quotes", "('a b', 1)", ()),
        RouteVectorTestCase(
            "distinct whole keys", f"({WHOLE.format(1)}, 'x'), ({TWO}, 'y')", (SITE,)
        ),
        RouteVectorTestCase(
            "one whole number twice", f"({TWO}, 'x'), ({WHOLE.format(2)}, 'y')", ()
        ),
        RouteVectorTestCase("text beside a number", f"('a', 'x'), ({TWO}, 'y')", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_constructed_map_when_closing_sites_then_require_distinct_literal_keys(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        f"SELECT list_transform([list_filter([{test_case.value}], lambda pair: pair[1] IS NOT NULL)], "
        "lambda pairs: CASE WHEN list_unique(list_transform(pairs, lambda pair: pair[1])) < len(pairs) "
        "THEN CAST(CAST(CAST('sqlbabel:100103#0123456789ab: Duplicate field key' AS INTEGER) "
        'AS "NULL") AS MAP(VARCHAR, DECIMAL(38,0))) ELSE map_from_entries(pairs) END)[1]'
    )
    row: Row = {"conversion": {"setup": [], "sql": sql}}
    assert closed_sites(row=row, program={"sql": ""}, observed="rows") == set(
        test_case.expected_sites
    )
    shared: str = (
        sql
        + ", CAST(CAST('sqlbabel:100103#0123456789ab: Duplicate field key' AS INTEGER) AS \"NULL\")"
    )
    row["conversion"]["sql"] = shared
    assert not closed_sites(row=row, program={"sql": ""}, observed="rows")


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("cell spellings", f"CAST({CELLS} AS JSON)", ("0123456789ab",)),
        RouteVectorTestCase("listed numbers", "CAST(to_json([1.5, 2]) AS JSON)", ()),
        RouteVectorTestCase(
            "raw input in one branch",
            f'CAST(CASE WHEN x THEN {CELLS} ELSE "INPUT"."J" END AS JSON)',
            (),
        ),
        RouteVectorTestCase(
            "shadowed binding",
            f'CAST(list_transform([{CELLS}],lambda cells: list_transform(["INPUT"."J"],'
            "lambda cells: cells)[1])[1] AS JSON)",
            (),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_array_membership_when_closing_sites_then_require_cell_lists_and_a_scalar_literal(
    test_case: RouteVectorTestCase,
) -> None:
    def contains(scalar: str) -> str:
        return (
            f"SELECT list_transform([struct_pack(v := CAST(to_json({scalar}) AS JSON), "
            f"a := {test_case.value})], lambda p: (CASE WHEN p['a'] IS NULL OR p['v'] IS NULL "
            "THEN NULL WHEN json_type(p['a']) <> 'ARRAY' THEN CAST(CAST(CAST('json_fidelity#"
            '0123456789ab: ARRAY_CONTAINS of a value other than an array\' AS INTEGER) AS "NULL") '
            "AS BOOLEAN) WHEN json_type(p['v']) IN ('OBJECT', 'ARRAY', 'DOUBLE') OR list_bool_or("
            "list_transform(json_extract(p['a'], '$[*]'), lambda e: json_type(e) = 'DOUBLE' AND "
            "NOT regexp_full_match(CAST(e AS VARCHAR), '-?[0-9]+\\.[0-9]*[1-9]'))) THEN CAST(CAST("
            "CAST('json_fidelity#0123456789ab: ARRAY_CONTAINS comparing decimal or nested values' "
            "AS INTEGER) AS \"NULL\") AS BOOLEAN) ELSE list_contains(CAST(json_extract(p['a'], "
            "'$[*]') AS VARCHAR[]), CAST(p['v'] AS VARCHAR)) END))[1]"
        )

    row: Row = {"conversion": {"setup": [], "sql": contains("'89283082803ffff'")}}
    assert closed_sites(row=row, program={"sql": ""}, observed="rows") == set(
        test_case.expected_sites
    )
    row["conversion"]["sql"] = contains("1.5")
    assert not closed_sites(row=row, program={"sql": ""}, observed="rows")


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase(
            "largest unsigned integer",
            "CAST(18446744073709551615 AS DECIMAL(38,0))",
            ("0123456789ab", "ba9876543210"),
        ),
        RouteVectorTestCase(
            "null integer", "CAST(NULL AS DECIMAL(38,0))", ("0123456789ab", "ba9876543210")
        ),
        RouteVectorTestCase(
            "integer read as a double", "CAST(18446744073709551616 AS DECIMAL(38,0))", ()
        ),
        RouteVectorTestCase("decimal text", "'1.5'", ()),
        RouteVectorTestCase(
            "smallest signed integer",
            "CAST(-9223372036854775808 AS DECIMAL(38,0))",
            ("0123456789ab", "ba9876543210"),
        ),
        RouteVectorTestCase(
            "below the smallest signed integer", "CAST(-9223372036854775809 AS DECIMAL(38,0))", ()
        ),
        RouteVectorTestCase(
            "checked site read twice",
            "'#ba9876543210' AS \"X\", CAST(1 AS DECIMAL(38,0))",
            (),
        ),
        RouteVectorTestCase(
            "input beside a subquery",
            '(SELECT CAST(18446744073709551616 AS DECIMAL(38,0))) AS "D", CAST(1 AS DECIMAL(38,0))',
            (),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_checked_integer_member_when_closing_sites_then_require_a_json_integer_input(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        'WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '
        f'{test_case.value} AS "C") SELECT list_transform([struct_pack(v := CAST('
        'sqlbabel.json_checked_v7(\'#ba9876543210\', CAST(CAST("INPUT"."C" AS VARCHAR) AS VARCHAR), '
        f"false, CAST([] AS VARCHAR[]), ['$']) AS JSON), a := CAST({CELLS} AS JSON))], lambda p: "
        "(CASE WHEN p['a'] IS NULL OR p['v'] IS NULL THEN NULL WHEN json_type(p['a']) <> 'ARRAY' "
        "THEN CAST(CAST(CAST('json_fidelity#0123456789ab: ARRAY_CONTAINS of a value other than an "
        "array' AS INTEGER) AS \"NULL\") AS BOOLEAN) WHEN json_type(p['v']) IN ('OBJECT', 'ARRAY', "
        "'DOUBLE') OR list_bool_or(list_transform(json_extract(p['a'], '$[*]'), lambda e: "
        "json_type(e) = 'DOUBLE' AND NOT regexp_full_match(CAST(e AS VARCHAR), "
        "'-?[0-9]+\\.[0-9]*[1-9]'))) THEN CAST(CAST(CAST('json_fidelity#0123456789ab: ARRAY_CONTAINS "
        'comparing decimal or nested values\' AS INTEGER) AS "NULL") AS BOOLEAN) ELSE list_contains('
        "CAST(json_extract(p['a'], '$[*]') AS VARCHAR[]), CAST(p['v'] AS VARCHAR)) END))[1] AS \"R\" "
        'FROM "INPUT"'
    )
    row: Row = {"conversion": {"setup": [], "sql": sql}}
    assert closed_sites(row=row, program={"sql": ""}, observed="rows") == set(
        test_case.expected_sites
    )


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("cell list", CELLS, ("0123456789ab",)),
        RouteVectorTestCase(
            "raise read as JSON",
            "CAST(CAST(CAST('Invalid H3 target resolution' AS INTEGER) AS \"NULL\") AS JSON)",
            ("0123456789ab",),
        ),
        RouteVectorTestCase("parsed input", 'CAST("INPUT"."C" AS JSON)', ()),
    ),
    ids=lambda case: case.description,
)
def test_given_variant_output_of_a_matching_error_when_composing_then_require_a_cell_list(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        "SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#0123456789ab', \"R\") AS JSON) "
        'AS "R") FROM (WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '
        f'\'8928308280fffff\' AS "C") SELECT {test_case.value} AS "R" FROM "INPUT") '
        'AS "_sqlbabel_output"'
    )
    row: Row = {"conversion": {"setup": [], "sql": sql}, "expected": {"columns": []}}
    expected: str | None = next(iter(test_case.expected_sites), None)
    assert _array_output_site(row=row, program={"sql": ""}, observed="matching_error") == expected
    assert _array_output_site(row=row, program={"sql": ""}, observed="rows") is None


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("same key", "text/plain", ("0123456789ab",)),
        RouteVectorTestCase("other key", "text/html", ()),
        RouteVectorTestCase("nested key", "text.plain", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_singleton_text_when_closing_sites_then_require_the_exact_path(
    test_case: RouteVectorTestCase,
) -> None:
    sql: str = (
        "SELECT sqlbabel.variant_text_v2('#0123456789ab', "
        f"json_extract(json_object('text/plain', 'hello'), '$.\"{test_case.value}\"'))"
    )
    row: Row = {"conversion": {"setup": ["writer"], "sql": sql}}
    program: Row = {"registered_setup": ["writer"], "sql": "SELECT 'hello'"}
    assert closed_sites(row=row, program=program, observed="rows") == set(test_case.expected_sites)
    program["registered_setup"] = ["changed"]
    assert not closed_sites(row=row, program=program, observed="rows")


@pytest.mark.parametrize(
    "test_case",
    (
        RouteCellTestCase("nested layout", "OBJECT", '{"a": {"b": [1]}}', '{"a":{"b":[1]}}', True),
        RouteCellTestCase("nested boolean", "OBJECT", '{"a":[1]}', '{"a":[true]}', False),
        RouteCellTestCase(
            "sorted keys", "OBJECT", '{"B":1,"a":{"x":2,"y":3}}', '{"B":1,"a":{"x":2,"y":3}}', True
        ),
        RouteCellTestCase("sorted key value", "OBJECT", '{"a":1,"b":2}', '{"a":1,"b":3}', False),
        RouteCellTestCase("components", "VECTOR", (1, 2.5), '["1.0","2.5"]', True),
        RouteCellTestCase("short", "VECTOR", (1, 2.5), '["1.0"]', False),
        RouteCellTestCase("order", "VECTOR", (1, 2.5), '["2.5","1"]', False),
        RouteCellTestCase("decimal append", "appended_array", "[1.5]", "[1.50]", True),
        RouteCellTestCase("typed append", "appended_array", "[true]", "[1]", False),
        RouteCellTestCase("object append", "appended_array", '[{"k":1}]', '[{"j":1}]', False),
        RouteCellTestCase("wrapped text", "appended_array", '["[1]"]', "[[1]]", False),
        RouteCellTestCase("map layout", "VARIANT", '{ "a": 2 }', '{"a":2}', True),
        RouteCellTestCase("map precedence", "VARIANT", '{"a":2}', '{"a":1}', False),
        RouteCellTestCase("empty map", "VARIANT", "{}", "{ }", True),
        RouteCellTestCase("NULL map value", "VARIANT", '{"a":null}', '{"a": null}', True),
        RouteCellTestCase("NULL value or none", "VARIANT", '{"a":null}', "{}", False),
        RouteCellTestCase("zip", "ARRAY", '[{ "$1": true }]', '[{"$1":true}]', True),
        RouteCellTestCase("zip boolean", "ARRAY", '[{"$1":true}]', '[{"$1":1}]', False),
        RouteCellTestCase("zip object", "ARRAY", '[{"$1":1}]', '[[["$1","int",1]]]', False),
        RouteCellTestCase(
            "exponent layout",
            "ARRAY",
            "[3.000000e+00, -4.5]",
            "[3.000000000000000e+00,-4.5e0]",
            True,
        ),
        RouteCellTestCase("exponent value", "ARRAY", "[3.5e+00]", "[3.25e+00]", False),
        RouteCellTestCase("float is not integer", "ARRAY", "[3.0]", "[3]", False),
        RouteCellTestCase("map entries", "ARRAY", ENTRIES, ENTRIES, True),
        RouteCellTestCase("entry value", "ARRAY", ENTRIES, ENTRIES.replace("1", "2"), False),
        RouteCellTestCase(
            "entries are not positions",
            "ARRAY",
            ENTRIES,
            '[{"$1":"a","$2":1},{"$1":"b","$2":null}]',
            False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_nested_results_when_comparing_then_preserve_width_order_and_types(
    test_case: RouteCellTestCase,
) -> None:
    left: object = _cell(value=test_case.source, kind=test_case.kind)
    right: object = _cell(value=test_case.target, kind=test_case.kind)
    assert (left == right) is test_case.expected_equal


@pytest.mark.parametrize(
    "test_case",
    (
        RouteCellRefusalTestCase("unsorted Databricks text", "OBJECT", '{"b":2,"a":1}', KEY_ORDER),
        RouteCellRefusalTestCase(
            "unsorted Snowflake value", "OBJECT", '{"b": 2, "a": 1}', KEY_ORDER
        ),
        RouteCellRefusalTestCase("nested unsorted", "OBJECT", '{"a":{"y":2,"x":1}}', KEY_ORDER),
        RouteCellRefusalTestCase("duplicate key", "OBJECT", '{"a":1,"a":1}', KEY_ORDER),
        RouteCellRefusalTestCase("non-ASCII key", "OBJECT", '{"a":1,"\u00e9":2}', KEY_ORDER),
    ),
    ids=lambda case: case.description,
)
def test_given_object_keys_not_unique_ascii_and_sorted_when_comparing_then_refuse(
    test_case: RouteCellRefusalTestCase,
) -> None:
    with pytest.raises(InputMismatch, match=test_case.expected_error):
        _cell(value=test_case.value, kind=test_case.kind)


@pytest.mark.parametrize(
    "test_case",
    (
        RouteDifferenceTestCase("disclosed", "allowed", "a", "b", "rounding"),
        RouteDifferenceTestCase("default", "default", "a", "b", None),
        RouteDifferenceTestCase("changed DuckDB rows", "allowed", "c", "b", None),
        RouteDifferenceTestCase("changed target receipt", "allowed", "a", "c", None),
        RouteDifferenceTestCase(
            "ClickHouse default", "default", "a", "b", "rounding", "clickhouse"
        ),
        RouteDifferenceTestCase("changed ClickHouse rows", "default", "c", "b", None, "clickhouse"),
    ),
    ids=lambda case: case.description,
)
def test_given_reviewed_difference_when_replayed_then_only_exact_opt_in_rows_are_disclosed(
    test_case: RouteDifferenceTestCase, monkeypatch: pytest.MonkeyPatch
) -> None:
    row: Row = {
        "ref": "example",
        "mode": test_case.mode,
        "hash": "source",
        "expected": {},
        "order": "Ordered",
        "conversion": {"sql": "SELECT 0.1 + 0.2", "provenance": {"divergences": {}}},
    }
    link: Row = {"writer": {"target": test_case.target}, "program": {"divergences": {}}}
    key: str = difference_key(
        row=row, link=link, receipt={"metadata_sha256": "b"}, middle="a", observed="reader_mismatch"
    )
    reviews: list[Row] = [
        {"sha256": "another program", "warning": "another program's difference"},
        {"sha256": key, "warning": "rounding"},
    ]
    monkeypatch.setitem(_reviews(), "example", reviews)
    warning: str | None = reviewed_warning(
        row=row,
        link=link,
        receipt={"metadata_sha256": test_case.receipt},
        middle=test_case.middle,
        observed="reader_mismatch",
    )
    assert warning == test_case.expected_warning
    stepped: Row = {
        "writer": link["writer"],
        "program": {"provenance": {"divergences": {}}},
        "policy_report": {"divergences": {}, "notes": []},
    }
    assert (
        reviewed_warning(
            row=row,
            link=stepped,
            receipt={"metadata_sha256": "b"},
            middle="a",
            observed="reader_mismatch",
        )
        is None
    )


@pytest.mark.parametrize(
    "test_case",
    (
        ClickhouseNanTestCase("signed NaN", "Nullable(Float64)", "-nan", "nan"),
        ClickhouseNanTestCase("negative infinity", "Float64", "-inf", "-inf"),
        ClickhouseNanTestCase("text", "String", "-nan", "-nan"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_clickhouse_nan_when_building_its_receipt_then_compare_it_as_nan(
    test_case: ClickhouseNanTestCase,
) -> None:
    result: Row = {
        "target": "clickhouse",
        "columns": [{"name": "R", "type_text": test_case.type_text}],
        "rows": [[test_case.cell]],
    }
    receipt: Row = control_receipt(result=result, source="source")
    assert receipt[SUPPLEMENT]["rows"] == [[test_case.expected_cell]]
    assert receipt["sha256"] == fingerprint(result)


@pytest.mark.parametrize(
    "test_case",
    (
        RouteObservationTestCase("reader", "SELECT 'b' AS R", "b", "reader_mismatch"),
        RouteObservationTestCase("writer", "SELECT 'a' AS R", "b", "target_mismatch"),
        RouteObservationTestCase("no replay", "SELECT 'a' AS R", "a", "engine_changed"),
    ),
    ids=lambda case: case.description,
)
def test_given_unpaired_engine_when_rows_differ_then_report_the_mismatch_without_credit(
    test_case: RouteObservationTestCase, tmp_path: Path
) -> None:
    table: pa.Table = pa.table({"R": ["a"]})
    with pa.ipc.new_file(str(tmp_path / "case.arrow"), table.schema) as writer:
        writer.write_table(table)
    source: Row = {
        "outcome": "rows",
        "error": None,
        "duckdb_version": "v2.0.0",
        "arrow_sha256": digest((tmp_path / "case.arrow").read_bytes()),
        "row_count": 1,
        "columns": [{"name": "R", "type_name": "TEXT"}],
    }
    (tmp_path / "case.json").write_text(json.dumps(source))
    row: Row = {
        "hash": "case",
        "order": "Ordered",
        "expected": source,
        "conversion": {"sql": test_case.sql, "setup": []},
    }
    target: Row = {"outcome": "rows", "columns": [{"name": "R", "type_name": "STRING"}]}
    receipt: Row = {"metadata": json.dumps(target), SUPPLEMENT: {"rows": [(test_case.target,)]}}
    with duckdb.connect() as connection:
        observed, _ = compare_rows(
            connection=connection, row=row, receipt=receipt, results=tmp_path
        )
    assert observed == test_case.expected_observation


@pytest.mark.parametrize(
    "test_case",
    (
        TemporalObservationTestCase(
            "exact", "'00:00:00.000000001'::TIME_NS", "00:00:00.000000001", "rows"
        ),
        TemporalObservationTestCase(
            "reader ns", "TIME '00:00:00'", "00:00:00.000000001", "reader_mismatch"
        ),
        TemporalObservationTestCase(
            "writer ns", "'00:00:00.000000001'::TIME_NS", "00:00:00", "target_mismatch"
        ),
        TemporalObservationTestCase(
            "text", "'00:00:00.000000001'", "00:00:00.000000001", "review_schema"
        ),
        TemporalObservationTestCase(
            "null to midnight",
            "NULL::TIME",
            "00:00:00",
            "target_mismatch",
            values=pa.array([None, None], pa.time64("ns")),
        ),
        TemporalObservationTestCase(
            "year zero",
            "DATE '0000-12-31'",
            "0000-12-31",
            "rows",
            kind="DATE",
            writer="databricks",
            values=pa.array([-719163, None, 0, 2932897], pa.date32()),
            extra_sql=" UNION ALL SELECT DATE '1970-01-01' UNION ALL SELECT DATE '10000-01-01'",
            extra_rows=(("1970-01-01",), ("+10000-01-01",)),
        ),
        TemporalObservationTestCase(
            "day difference",
            "DATE '0000-12-31'",
            "0001-01-01",
            "target_mismatch",
            kind="DATE",
            writer="databricks",
            values=pa.array([-719163, None, 0, 2932897], pa.date32()),
            extra_sql=" UNION ALL SELECT DATE '1970-01-01' UNION ALL SELECT DATE '10000-01-01'",
            extra_rows=(("1970-01-01",), ("+10000-01-01",)),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_temporal_receipt_when_comparing_then_preserve_the_physical_value(
    test_case: TemporalObservationTestCase, tmp_path: Path
) -> None:
    kind: str = test_case.kind
    values: pa.Array = test_case.values
    table: pa.Table = pa.table({"R": values})
    with pa.ipc.new_file(str(tmp_path / "case.arrow"), table.schema) as writer:
        writer.write_table(table)
    source: Row = {
        "outcome": "rows",
        "error": None,
        "duckdb_version": "v" + duckdb.__version__,
        "arrow_sha256": digest((tmp_path / "case.arrow").read_bytes()),
        "row_count": len(values),
        "columns": [{"name": "R", "type_name": kind}],
    }
    (tmp_path / "case.json").write_text(json.dumps(source))
    row: Row = {
        "hash": "case",
        "order": "Ordered",
        "expected": source,
        "conversion": {
            "sql": f"SELECT {test_case.sql} AS R UNION ALL SELECT NULL{test_case.extra_sql}",
            "setup": [],
        },
    }
    result: Row = {
        "target": test_case.writer,
        "columns": [{"name": "R", "type_text": kind}],
        "rows": [[test_case.target], [None], *test_case.extra_rows],
    }
    with duckdb.connect() as connection:
        observed, _ = compare_rows(
            connection=connection,
            row=row,
            receipt=control_receipt(result=result, source="case"),
            results=tmp_path,
        )
    assert observed == test_case.expected_observation


RAISED: str = "sqlbabel:100051#0123456789ab: Division by zero"
RAISED_READER: str = f"SELECT CAST('{RAISED}' AS INTEGER)"


@pytest.mark.parametrize(
    "test_case",
    (
        RouteErrorTestCase(
            "native division by zero",
            "databricks",
            "22012",
            "[DIVIDE_BY_ZERO] Division by zero. SQLSTATE: 22012",
            "SELECT 1 % 0",
            "matching_error",
        ),
        RouteErrorTestCase(
            "native overflow",
            "databricks",
            "22003",
            "[NUMERIC_VALUE_OUT_OF_RANGE] 99999.99 cannot be represented. SQLSTATE: 22003",
            "SELECT CAST(99999.99 AS DECIMAL(5,2))",
            "matching_error",
            "22003",
        ),
        RouteErrorTestCase(
            "an integer cast out of range, as DuckDB 2.0.1 spells it",
            "databricks",
            "22003",
            "[NUMERIC_VALUE_OUT_OF_RANGE] -9007199254740993 cannot be represented. SQLSTATE: 22003",
            "SELECT CAST(CAST(-9007199254740993 AS BIGINT) AS INTEGER)",
            "matching_error",
            "22003",
        ),
        RouteErrorTestCase(
            "a cast failure for a division by zero",
            "databricks",
            "22018",
            "[CAST_INVALID_INPUT] The value 'x' cannot be cast. SQLSTATE: 22018",
            RAISED_READER,
            "review_error_vs_error",
        ),
        RouteErrorTestCase(
            "the source's own Snowflake code",
            "databricks",
            "P0001",
            f"[USER_RAISED_EXCEPTION] {RAISED} SQLSTATE: P0001",
            RAISED_READER,
            "matching_error",
        ),
        RouteErrorTestCase(
            "the source's own code without the trailing state",
            "databricks",
            "P0001",
            f"[USER_RAISED_EXCEPTION] {RAISED}",
            RAISED_READER,
            "matching_error",
        ),
        RouteErrorTestCase(
            "a wrapper after other text",
            "databricks",
            "P0001",
            f"Error: [USER_RAISED_EXCEPTION] {RAISED} SQLSTATE: P0001",
            RAISED_READER,
            "review_error_vs_error",
        ),
        RouteErrorTestCase(
            "another Snowflake code",
            "databricks",
            "P0001",
            "[USER_RAISED_EXCEPTION] sqlbabel:100038#0123456789ab: Numeric value is not recognized SQLSTATE: P0001",
            RAISED_READER,
            "review_error_vs_error",
        ),
        RouteErrorTestCase(
            "a domain guard",
            "databricks",
            "P0001",
            "[USER_RAISED_EXCEPTION] a text outside the closed input SQLSTATE: P0001",
            RAISED_READER,
            "review_error_vs_error",
        ),
        RouteErrorTestCase(
            "a syntax error in the same state",
            "databricks",
            "42601",
            "[PARSE_SYNTAX_ERROR] Syntax error at or near 'x'. SQLSTATE: 42601",
            RAISED_READER,
            "review_error_vs_error",
            "42601",
        ),
        RouteErrorTestCase(
            "ClickHouse raises the source's own code by throwIf",
            "clickhouse",
            "",
            f"Code: 395. DB::Exception: {RAISED}: while executing 'FUNCTION throwIf(x)'. "
            "(FUNCTION_THROW_IF_VALUE_IS_NON_ZERO) (version 26.1.12.23 (official build))",
            RAISED_READER,
            "matching_error",
        ),
        RouteErrorTestCase(
            "ClickHouse raises another Snowflake code by throwIf",
            "clickhouse",
            "",
            "Code: 395. DB::Exception: sqlbabel:100038#0123456789ab: Numeric value is not "
            "recognized: while executing 'FUNCTION throwIf(x)'. "
            "(FUNCTION_THROW_IF_VALUE_IS_NON_ZERO) (version 26.1.12.23 (official build))",
            RAISED_READER,
            "review_error_vs_error",
        ),
        RouteErrorTestCase(
            "a ClickHouse error that only quotes the code",
            "clickhouse",
            "",
            f"Code: 44. DB::Exception: {RAISED}: while executing 'FUNCTION match(x)'. "
            "(ILLEGAL_COLUMN) (version 26.1.12.23 (official build))",
            RAISED_READER,
            "review_error_vs_error",
        ),
        RouteErrorTestCase(
            "BigQuery raises the source's own code",
            "bigquery",
            "invalidQuery",
            RAISED,
            RAISED_READER,
            "matching_error",
        ),
        RouteErrorTestCase(
            "BigQuery division by zero",
            "bigquery",
            "invalidQuery",
            "division by zero: MOD(1, 0)",
            RAISED_READER,
            "matching_error",
        ),
        RouteErrorTestCase(
            "BigQuery numeric overflow casting to NUMERIC",
            "bigquery",
            "invalidQuery",
            "numeric overflow casting to NUMERIC: 1e40",
            RAISED_READER,
            "matching_error",
            "22003",
        ),
        RouteErrorTestCase(
            "BigQuery Integer Overflow casting to INT64",
            "bigquery",
            "invalidQuery",
            "Integer Overflow casting to INT64: 1e40",
            RAISED_READER,
            "matching_error",
            "22003",
        ),
        RouteErrorTestCase(
            "BigQuery double overflow",
            "bigquery",
            "invalidQuery",
            "double overflow: 1e308 * 10",
            RAISED_READER,
            "matching_error",
            "22003",
        ),
        RouteErrorTestCase(
            "BigQuery Floating point overflow in function",
            "bigquery",
            "invalidQuery",
            "Floating point overflow in function: POW",
            RAISED_READER,
            "matching_error",
            "22003",
        ),
        RouteErrorTestCase(
            "BigQuery Bad int64 value",
            "bigquery",
            "invalidQuery",
            "Bad int64 value: x",
            RAISED_READER,
            "matching_error",
            "22018",
        ),
        RouteErrorTestCase(
            "BigQuery Bad double value",
            "bigquery",
            "invalidQuery",
            "Bad double value: x",
            RAISED_READER,
            "matching_error",
            "22018",
        ),
        RouteErrorTestCase(
            "BigQuery Bad numeric value",
            "bigquery",
            "invalidQuery",
            "Bad numeric value: x",
            RAISED_READER,
            "matching_error",
            "22018",
        ),
        RouteErrorTestCase(
            "BigQuery Bad bignumeric value",
            "bigquery",
            "invalidQuery",
            "Bad bignumeric value: x",
            RAISED_READER,
            "matching_error",
            "22018",
        ),
        RouteErrorTestCase(
            "BigQuery names another class",
            "bigquery",
            "invalidQuery",
            "Bad int64 value: x",
            RAISED_READER,
            "review_error_vs_error",
        ),
        RouteErrorTestCase(
            "BigQuery names its class after other text",
            "bigquery",
            "invalidQuery",
            "Error: division by zero: MOD(1, 0)",
            RAISED_READER,
            "review_error_vs_error",
        ),
        RouteErrorTestCase(
            "a reader that no longer raises",
            "databricks",
            "22012",
            "[DIVIDE_BY_ZERO] Division by zero. SQLSTATE: 22012",
            "SELECT 1",
            "reader_mismatch",
        ),
        RouteErrorTestCase(
            "a reader that fails a cast instead",
            "databricks",
            "22012",
            "[DIVIDE_BY_ZERO] Division by zero. SQLSTATE: 22012",
            "SELECT CAST('x' AS INTEGER)",
            "reader_mismatch",
        ),
        RouteErrorTestCase(
            "a reader that overflows instead",
            "databricks",
            "22012",
            "[DIVIDE_BY_ZERO] Division by zero. SQLSTATE: 22012",
            "SELECT 9223372036854775807::BIGINT + 1",
            "reader_mismatch",
        ),
        RouteErrorTestCase(
            "a reader that raises another Snowflake code",
            "databricks",
            "P0001",
            f"[USER_RAISED_EXCEPTION] {RAISED} SQLSTATE: P0001",
            "SELECT CAST('sqlbabel:100038#0123456789ab: Numeric value' AS INTEGER)",
            "reader_mismatch",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_both_engines_raise_when_comparing_then_require_the_same_data_exception(
    test_case: RouteErrorTestCase, tmp_path: Path
) -> None:
    source: Row = {
        "outcome": "error",
        "error": {"errno": 100051, "sqlstate": test_case.source_state},
        "duckdb_version": "v" + duckdb.__version__,
        "arrow_sha256": None,
        "row_count": None,
        "columns": [],
    }
    (tmp_path / "case.json").write_text(json.dumps(source))
    row: Row = {
        "hash": "case",
        "order": "Ordered",
        "expected": source,
        "conversion": {"sql": test_case.reader, "setup": []},
    }
    target: Row = {
        "outcome": "error",
        "columns": [],
        "error": {"sqlstate": test_case.sqlstate, "message": test_case.message},
        "source_dialect": test_case.dialect,
    }
    receipt: Row = {"metadata": json.dumps(target)}
    with duckdb.connect() as connection:
        observed, _ = compare_rows(
            connection=connection, row=row, receipt=receipt, results=tmp_path
        )
    assert observed == test_case.expected_observation


@pytest.mark.parametrize(
    "test_case",
    [
        RouteTriggerTestCase(
            description="matching error proves its own guard",
            observed="matching_error",
            expected_guard_gap=None,
            expected_policy_gap=None,
        ),
        RouteTriggerTestCase(
            description="rows leave the guard unproved",
            observed="rows",
            expected_guard_gap="guard_trigger_unproved",
            expected_policy_gap="reader_not_exact",
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_raised_reader_error_when_composing_then_the_observation_triggers_its_guard(
    test_case: RouteTriggerTestCase,
) -> None:
    conversion: Row = {
        "raises": {"0123456789ab": []},
        "sql": f"SELECT CAST(CAST('{RAISED}' AS INTEGER) AS \"NULL\")",
    }
    program: Row = {"sql": f"SELECT RAISE_ERROR('{RAISED}')"}
    target: Row = {"error": {"message": f"[USER_RAISED_EXCEPTION] {RAISED} SQLSTATE: P0001"}}
    receipt: Row = {"metadata": json.dumps(target)}
    link: Row = _observed_trigger(link={"key": "k"}, observed=test_case.observed, receipt=receipt)
    proof: Row = link.get("controls", {})
    assert (
        _guard_gap(conversion=conversion, program=program, proof=proof)
        == test_case.expected_guard_gap
    )
    reader: Row = {
        "baseline_statement": {"outcome": "matching_error"},
        "conversion": {"raises": {}, "provenance": {"divergences": {}}},
        "overrides": [],
        "expected_divergence": None,
    }
    gap: str | None = _policy_gap(
        row=reader, link={"program": {}}, previous=None, observed=test_case.observed, rules=({}, {})
    )
    assert gap == test_case.expected_policy_gap


@pytest.mark.parametrize(
    "test_case",
    (
        RouteRaiseTestCase(
            "a throwIf message carries the guard",
            f"SELECT toBool(throwIf(x > 1, '{RAISED}'))",
            "guard_trigger_unproved",
        ),
        RouteRaiseTestCase(
            "the message as data raises nothing",
            f"SELECT throwIf(x > 1, 'other'), '{RAISED}'",
            "guard_transfer_unproved",
        ),
        RouteRaiseTestCase(
            "another engine's raise is no ClickHouse raise",
            f"SELECT RAISE_ERROR('{RAISED}')",
            "guard_transfer_unproved",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_clickhouse_program_when_composing_then_its_guard_transfers_through_throw_if(
    test_case: RouteRaiseTestCase,
) -> None:
    conversion: Row = {
        "raises": {SITE: []},
        "sql": f"SELECT CAST(CAST('{RAISED}' AS INTEGER) AS \"NULL\")",
    }
    program: Row = {"sql": test_case.program, "profile": ROUTE_PROFILES[CLICKHOUSE]}
    assert (
        _guard_gap(conversion=conversion, program=program, proof={}) == test_case.expected_guard_gap
    )


STEP_MESSAGE: str = "sqlbabel: value #0123456789ab: out of range"


@pytest.mark.parametrize(
    "test_case",
    (
        RouteSteppedGuardTestCase(
            "a proven step's raised guard is covered",
            CLICKHOUSE,
            "snowflake.array_contains",
            f"SELECT throwIf(x > 1, '{STEP_MESSAGE}')",
            ["0123456789ab"],
        ),
        RouteSteppedGuardTestCase(
            "BigQuery raises the proven step's guard",
            BIGQUERY,
            "snowflake.float_sum",
            f"SELECT IF(x > 1, ERROR('{STEP_MESSAGE}'), x)",
            ["0123456789ab"],
        ),
        RouteSteppedGuardTestCase(
            "a similarly named function cannot prove a BigQuery guard",
            BIGQUERY,
            "snowflake.float_sum",
            f"SELECT OTHER_ERROR('{STEP_MESSAGE}')",
            [],
        ),
        RouteSteppedGuardTestCase(
            "an unproven step covers nothing",
            CLICKHOUSE,
            "snowflake.json_output",
            f"SELECT throwIf(x > 1, '{STEP_MESSAGE}')",
            [],
        ),
        RouteSteppedGuardTestCase(
            "a guard the program never raises is not covered",
            CLICKHOUSE,
            "snowflake.array_contains",
            f"SELECT throwIf(x > 1, 'other'), '{STEP_MESSAGE}'",
            [],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_stepped_guard_when_composing_then_only_a_proven_raised_guard_closes(
    test_case: RouteSteppedGuardTestCase,
) -> None:
    step_sql: str = f"SELECT sqlbabel_step('{test_case.step}', has(a, 1), '{STEP_MESSAGE}')"
    row: Row = {"conversion": {"step_sql": {test_case.target: step_sql}}}
    program: Row = {"sql": test_case.program, "profile": ROUTE_PROFILES[test_case.target]}
    tags: list[str] = _stepped_guards(
        row=row,
        program=program,
        target=test_case.target,
        proven=frozenset({"snowflake.array_contains", "snowflake.float_sum"}),
    )
    assert tags == test_case.expected_tags


@pytest.mark.parametrize(
    "test_case",
    (
        RouteSnapshotTestCase("same format", ("csv_in", "CSV", "|", "0", None), True),
        RouteSnapshotTestCase("other header count", ("csv_in", "CSV", "|", "1", None), False),
        RouteSnapshotTestCase("other delimiter", ("csv_in", "CSV", ",", "0", None), False),
        RouteSnapshotTestCase("header count as text", ("csv_in", "CSV", "|", "0.5", None), False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_file_format_catalogue_when_snapshotting_then_compare_text_and_numeric_fields(
    test_case: RouteSnapshotTestCase, tmp_path: Path
) -> None:
    table: pa.Table = pa.table(
        {
            "NAME": ["csv_in"],
            "FILE_FORMAT_TYPE": ["CSV"],
            "FIELD_DELIMITER": ["|"],
            "SKIP_HEADER": pa.array([0], type=pa.decimal128(38, 0)),
            "COMMENT": pa.array([None], type=pa.string()),
        }
    )
    with pa.ipc.new_file(str(tmp_path / "case.arrow"), table.schema) as writer:
        writer.write_table(table)
    text: Row = {"type_name": "TEXT"}
    number: Row = {"type_name": "FIXED", "precision": 38, "scale": 0}
    source: Row = {
        "arrow_sha256": digest((tmp_path / "case.arrow").read_bytes()),
        "row_count": 1,
        "columns": [
            {"name": "NAME", **text},
            {"name": "FILE_FORMAT_TYPE", **text},
            {"name": "FIELD_DELIMITER", **text},
            {"name": "SKIP_HEADER", **number},
            {"name": "COMMENT", **text},
        ],
    }
    string: Row = {"type_text": "STRING"}
    decimal: Row = {"type_text": "DECIMAL(38,0)", "type_precision": 38, "type_scale": 0}
    target: Row = {
        "columns": [
            {"name": "NAME", **string},
            {"name": "FILE_FORMAT_TYPE", **string},
            {"name": "FIELD_DELIMITER", **string},
            {"name": "SKIP_HEADER", **decimal},
            {"name": "COMMENT", **string},
        ],
        "row_count": 1,
        "rows": [list(test_case.target_row)],
    }
    with duckdb.connect() as connection:
        cursor: duckdb.DuckDBPyConnection = connection.execute(
            "SELECT 'csv_in' AS name, 'CSV' AS file_format_type, '|' AS field_delimiter, "
            "CAST(0 AS DECIMAL(38,0)) AS skip_header, CAST(NULL AS VARCHAR) AS comment"
        )
        matched: bool = _snapshot(
            cursor=cursor,
            data=(tmp_path / "case.arrow").read_bytes(),
            source=source,
            target=target,
            catalogue="file_formats",
        )
    assert matched is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        RouteArrayTestCase("isolated", "new", 2, "rows"),
        RouteArrayTestCase("changed setup", "new", 1, "requires_script"),
        RouteArrayTestCase("wrong snapshot", "old", 2, "target_mismatch"),
    ),
    ids=lambda case: case.description,
)
def test_given_catalogue_setup_when_replaying_then_isolate_the_snapshot(
    test_case: RouteArrayTestCase, tmp_path: Path
) -> None:
    table: pa.Table = pa.table({"R": ["new"]})
    with pa.ipc.new_file(str(tmp_path / "case.arrow"), table.schema) as writer:
        writer.write_table(table)
    source: Row = {
        "outcome": "rows",
        "error": None,
        "duckdb_version": "v" + duckdb.__version__,
        "arrow_sha256": digest((tmp_path / "case.arrow").read_bytes()),
        "row_count": 1,
        "columns": [{"name": "R", "type_name": "TEXT"}],
    }
    (tmp_path / "case.json").write_text(json.dumps(source))
    setup: list[str] = ["CREATE TABLE items(R VARCHAR)", "INSERT INTO items VALUES ('new')"]
    row: Row = {
        "hash": "case",
        "order": "Ordered",
        "expected": source,
        "conversion": {"sql": "SELECT R FROM items", "setup": setup},
    }
    target: Row = {"outcome": "rows", "columns": [{"name": "R", "type_name": "STRING"}]}
    receipt: Row = {
        "metadata": json.dumps(target),
        SUPPLEMENT: {"rows": [(test_case.target,)], "target": "databricks"},
        "closed_setup": setup[: test_case.setup_length],
    }
    with duckdb.connect() as connection:
        connection.execute("CREATE TABLE items AS SELECT 'old' AS R")
        observed, _ = compare_rows(
            connection=connection, row=row, receipt=receipt, results=tmp_path
        )
        assert connection.execute("SELECT R FROM items").fetchall() == [("old",)]
    assert observed == test_case.expected_observation


@pytest.mark.parametrize(
    "test_case",
    (
        RouteArrayTestCase("nested", '[["a",1],["a",1]]', 2, "rows"),
        RouteArrayTestCase("type", '[["a","1"],["a",1]]', 2, "target_mismatch"),
        RouteArrayTestCase("multiplicity", '[["a",1]]', 2, "target_mismatch"),
        RouteArrayTestCase("other setup", '[["a",1],["a",1]]', 1, "requires_script"),
    ),
    ids=lambda case: case.description,
)
def test_given_closed_arrays_when_replaying_then_require_registered_setup_and_exact_elements(
    test_case: RouteArrayTestCase, tmp_path: Path
) -> None:
    table: pa.Table = pa.table({"R": ['[ ["a", 1], ["a", 1] ]']})
    with pa.ipc.new_file(str(tmp_path / "case.arrow"), table.schema) as writer:
        writer.write_table(table)
    source: Row = {
        "outcome": "rows",
        "error": None,
        "duckdb_version": "v" + duckdb.__version__,
        "arrow_sha256": digest((tmp_path / "case.arrow").read_bytes()),
        "row_count": 1,
        "columns": [{"name": "R", "type_name": "ARRAY"}],
    }
    (tmp_path / "case.json").write_text(json.dumps(source))
    setup: list[str] = ["CREATE SCHEMA sample", "CREATE MACRO sample.pair(x) AS [x, x]"]
    row: Row = {
        "hash": "case",
        "order": "Ordered",
        "expected": source,
        "conversion": {
            "sql": "SELECT to_json(sample.pair(json_array('a', 1))) AS R",
            "setup": setup,
        },
    }
    target: Row = {"outcome": "rows", "columns": [{"name": "R", "type_name": "STRING"}]}
    receipt: Row = {
        "metadata": json.dumps(target),
        SUPPLEMENT: {"rows": [(test_case.target,)], "target": "databricks"},
        "registered_setup": setup[: test_case.setup_length],
    }
    with duckdb.connect() as connection:
        observed, _ = compare_rows(
            connection=connection, row=row, receipt=receipt, results=tmp_path
        )
    assert observed == test_case.expected_observation


CHECKED_MAP: str = (
    "list_transform([list_filter([('a', 1)], lambda pair: pair[1] IS NOT NULL)], "
    "lambda pairs: CASE WHEN list_unique(list_transform(pairs, lambda pair: pair[1])) < len(pairs) "
    "THEN CAST(CAST('bad#abc: failed' AS INTEGER) AS MAP(VARCHAR, DECIMAL(38,0))) "
    "ELSE map_from_entries(pairs) END)[1]"
)


@pytest.mark.parametrize(
    "test_case",
    (
        RouteMapSchemaTestCase(
            "checked map", f"SELECT CAST(to_json({CHECKED_MAP}) AS JSON) AS R", "rows"
        ),
        RouteMapSchemaTestCase(
            "other map", "SELECT CAST(to_json(MAP {'a': 1}) AS JSON) AS R", "review_schema"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_variant_maps_when_replaying_then_admit_only_the_readers_map_constructors(
    test_case: RouteMapSchemaTestCase, tmp_path: Path
) -> None:
    table: pa.Table = pa.table({"R": ['{ "a": 1 }']})
    with pa.ipc.new_file(str(tmp_path / "case.arrow"), table.schema) as writer:
        writer.write_table(table)
    source: Row = {
        "outcome": "rows",
        "error": None,
        "duckdb_version": "v" + duckdb.__version__,
        "arrow_sha256": digest((tmp_path / "case.arrow").read_bytes()),
        "row_count": 1,
        "columns": [{"name": "R", "type_name": "VARIANT"}],
    }
    (tmp_path / "case.json").write_text(json.dumps(source))
    setup: list[str] = ["CREATE SCHEMA sample"]
    row: Row = {
        "hash": "case",
        "order": "Ordered",
        "expected": source,
        "conversion": {"sql": test_case.sql, "setup": setup},
    }
    target: Row = {"outcome": "rows", "columns": [{"name": "R", "type_name": "STRING"}]}
    receipt: Row = {
        "metadata": json.dumps(target),
        SUPPLEMENT: {"rows": [('{"a":1}',)], "target": "databricks"},
        "registered_setup": setup,
    }
    with duckdb.connect() as connection:
        observed, _ = compare_rows(
            connection=connection, row=row, receipt=receipt, results=tmp_path
        )
    assert observed == test_case.expected_observation


@pytest.mark.parametrize(
    "test_case",
    (
        RouteOutputSiteTestCase("array", ("ARRAY",), "'[1]'", "rows", SITE),
        RouteOutputSiteTestCase("whole-number map", ("VARIANT",), CHECKED_MAP, "rows", SITE),
        RouteOutputSiteTestCase("two maps", ("VARIANT", "VARIANT"), CHECKED_MAP, "rows", SITE),
        RouteOutputSiteTestCase("map and object", ("VARIANT", "OBJECT"), CHECKED_MAP, "rows", None),
        RouteOutputSiteTestCase(
            "fractional map",
            ("VARIANT",),
            CHECKED_MAP.replace("DECIMAL(38,0)", "DOUBLE"),
            "rows",
            None,
        ),
        RouteOutputSiteTestCase("other object", ("VARIANT",), "MAP {'a': 1}", "rows", None),
        RouteOutputSiteTestCase(
            "map of JSON", ("VARIANT",), CHECKED_MAP.replace("DECIMAL(38,0)", "JSON"), "rows", None
        ),
        RouteOutputSiteTestCase(
            "map beside a float",
            ("VARIANT",),
            f"{{'m': {CHECKED_MAP}, 'x': CAST(1.5 AS DOUBLE)}}",
            "rows",
            None,
        ),
        RouteOutputSiteTestCase("array that raised", ("ARRAY",), "'[1]'", "matching_error", None),
        RouteOutputSiteTestCase(
            "two sites", ("ARRAY", "ARRAY"), "'[1]'", "rows", None, second_site="0123456789ac"
        ),
        RouteOutputSiteTestCase(
            "two sites, the first raised inside",
            ("ARRAY", "ARRAY"),
            "'[1]'",
            "rows",
            None,
            second_site="0123456789ac",
            extra=f", CAST('bad#{SITE}: x' AS INTEGER) AS T",
        ),
        RouteOutputSiteTestCase(
            "site raised inside", ("ARRAY",), f"[CAST('bad#{SITE}: x' AS INTEGER)]", "rows", None
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_wrapped_output_when_composing_then_close_the_key_sort_only_where_no_number_changes(
    test_case: RouteOutputSiteTestCase,
) -> None:
    names: list[str] = ["R", "S"][: len(test_case.types)]
    sites: list[str] = [SITE, test_case.second_site]
    wrapped: str = ", ".join(
        f'CAST(sqlbabel.variant_json_text_v2(\'#{site}\', "{name}") AS JSON) AS "{name}"'
        for name, site in zip(names, sites, strict=False)
    )
    projections: str = ", ".join(f"to_json({test_case.projection}) AS {name}" for name in names)
    row: Row = {
        "conversion": {
            "setup": ["registered"],
            "sql": f"SELECT * REPLACE ({wrapped}) FROM (SELECT {projections}{test_case.extra})",
        },
        "expected": {
            "columns": [
                {"name": name, "type_name": kind}
                for name, kind in zip(names, test_case.types, strict=True)
            ]
        },
    }
    program: Row = {"registered_setup": ["registered"], "sql": ""}
    site: str | None = _array_output_site(row=row, program=program, observed=test_case.observed)
    assert site == test_case.expected_site


DUPLICATE: str = f"sqlbabel:100103#{'d' * 12}: Duplicate field key"
OWN_RAISE: str = f"SELECT CASE WHEN x THEN RAISE_ERROR('{DUPLICATE}') END"


@pytest.mark.parametrize(
    "test_case",
    (
        RouteErroredSiteTestCase(
            "the translation's own error",
            "matching_error",
            f"[USER_RAISED_EXCEPTION] {DUPLICATE} SQLSTATE: P0001",
            OWN_RAISE,
            SITE,
        ),
        RouteErroredSiteTestCase(
            "a malformed query",
            "matching_error",
            "[PARSE_SYNTAX_ERROR] Syntax error at or near 'MAP'. SQLSTATE: 42601",
            OWN_RAISE,
            None,
        ),
        RouteErroredSiteTestCase(
            "an error the translation does not raise",
            "matching_error",
            f"[USER_RAISED_EXCEPTION] {DUPLICATE} SQLSTATE: P0001",
            "SELECT 1",
            None,
        ),
        RouteErroredSiteTestCase(
            "an error the reader never raises",
            "matching_error",
            f"[USER_RAISED_EXCEPTION] {DUPLICATE.replace('d', 'e')} SQLSTATE: P0001",
            OWN_RAISE.replace("d", "e"),
            None,
        ),
        RouteErroredSiteTestCase(
            "a case that returned rows",
            "rows",
            f"[USER_RAISED_EXCEPTION] {DUPLICATE} SQLSTATE: P0001",
            OWN_RAISE,
            None,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_errored_case_when_composing_then_skip_the_key_sort_only_for_its_own_error(
    test_case: RouteErroredSiteTestCase,
) -> None:
    sql: str = (
        f"SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#{SITE}', \"R\") AS JSON) "
        f"AS \"R\") FROM (SELECT CASE WHEN x THEN CAST('{DUPLICATE}' AS INTEGER) END AS R)"
    )
    row: Row = {
        "conversion": {"setup": ["registered"], "sql": sql},
        "expected": {"columns": []},
    }
    program: Row = {"registered_setup": ["registered"], "sql": test_case.program}
    receipt: Row = {"metadata": json.dumps({"error": {"message": test_case.target_error}})}
    link: Row = _observed_trigger(
        link={"program": program}, observed=test_case.observed, receipt=receipt
    )
    site: str | None = _array_output_site(
        row=row, program=program, observed=test_case.observed, raised=link.get("raised")
    )
    assert site == test_case.expected_site


@pytest.mark.parametrize(
    "test_case",
    (
        RouteGuardTestCase("lost inner guard", "changed", (), "guard_transfer_unproved"),
        RouteGuardTestCase("missing control", "failed", (), "guard_trigger_unproved"),
        RouteGuardTestCase("retained and triggered", "failed", ("failed",), None),
    ),
    ids=lambda case: case.description,
)
def test_given_array_output_when_an_inner_guard_is_lost_then_refuse_credit(
    test_case: RouteGuardTestCase,
) -> None:
    sql: str = (
        "SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#0123456789ab', "
        '"R") AS JSON) AS "R") FROM ('
        "SELECT CASE WHEN x THEN '[1]' ELSE CAST('bad#abc: failed' AS INTEGER) END AS R FROM t)"
    )
    conversion: Row = {"setup": ["registered"], "sql": sql, "raises": ["0123456789ab", "abc"]}
    row: Row = {
        "conversion": conversion,
        "expected": {"columns": [{"name": "R", "type_name": "ARRAY"}]},
    }
    program: Row = {
        "registered_setup": ["registered"],
        "sql": "SELECT CASE WHEN x THEN '[1]' ELSE "
        f"RAISE_ERROR('bad#abc: {test_case.second_message}') END AS R FROM t",
    }
    proof: Row = {f"bad#abc: {message}": "receipt" for message in test_case.observed}
    site: str | None = _array_output_site(row=row, program=program, observed="rows")
    assert site == "0123456789ab"
    assert (
        _guard_gap(conversion=conversion, program=program, proof=proof, output_site=site)
        == test_case.expected_gap
    )


@pytest.mark.parametrize(
    "test_case",
    (
        RouteReplayTestCase("paired program", (), "VARCHAR", True),
        RouteReplayTestCase("changed type", (), "BLOB", False),
        RouteReplayTestCase("changed setup", ("SET TimeZone='UTC'",), "VARCHAR", False),
    ),
    ids=lambda case: case.description,
)
def test_given_paired_replay_when_engines_differ_then_require_the_reviewed_program(
    test_case: RouteReplayTestCase,
) -> None:
    row: Row = {
        "hash": "75696a91cbe5cf112ec9d741f714f36ea8937d70fbaab2f2a29358487046c8f9",
        "order": "Ordered",
        "expected": {
            "duckdb_version": "v2.0.0",
            "arrow_sha256": "4ac44d8afc2f9d35ca65ea599fea3c6309ad1dfa46bc87c501d7c8a25c8da836",
        },
        "conversion": {
            "sql": 'WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", CAST(1 AS DECIMAL(38,0)) AS "X") SELECT \'VARCHAR(9)[LOB]\' AS "R" FROM "INPUT"',
            "setup": list(test_case.setup),
        },
    }
    matched: bool = _same_engine_or_replayed(row=row, columns=[("R", test_case.column_type)])
    assert matched == test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        RouteGuardTestCase("both branches raised", "wide", ("letter", "wide"), None),
        RouteGuardTestCase("one shared ID", "wide", ("letter",), "guard_trigger_unproved"),
        RouteGuardTestCase("unchanged messages alone", "wide", (), "guard_trigger_unproved"),
        RouteGuardTestCase(
            "generic fallback", "other", ("letter", "wide"), "guard_transfer_unproved"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_shared_guard_id_when_composing_then_require_each_exact_trigger(
    test_case: RouteGuardTestCase,
) -> None:
    conversion: Row = {
        "raises": ["abc"],
        "sql": "CASE WHEN x THEN CAST('text#abc: letter' AS INTEGER) ELSE CAST('text#abc: wide' AS INTEGER) END",
    }
    program: Row = {
        "sql": f"CASE WHEN x THEN RAISE_ERROR('text#abc: letter') ELSE RAISE_ERROR('text#abc: {test_case.second_message}') END"
    }
    proof: Row = {f"text#abc: {message}": "receipt" for message in test_case.observed}
    assert _guard_gap(conversion=conversion, program=program, proof=proof) == test_case.expected_gap


@pytest.mark.parametrize(
    "test_case",
    (
        RoutePolicyTestCase("nonempty exact replay", "rows", (), None),
        RoutePolicyTestCase("empty is not a witness", "empty", (), "reader_not_exact"),
        RoutePolicyTestCase("different values", "target_mismatch", (), "reader_not_exact"),
        RoutePolicyTestCase("unchanged loud guard", "rows", ("numeric_range",), None),
        RoutePolicyTestCase(
            "a reviewed sum does not cover another use",
            "rows",
            ("limited",),
            "reader_notice_unproved",
        ),
        RoutePolicyTestCase("missing policy", "rows", ("unknown",), "reader_notice_unproved"),
        RoutePolicyTestCase("unfixed clock", "rows", ("current_time",), "reader_clock_unproved"),
    ),
    ids=lambda case: case.description,
)
def test_given_shape_only_when_replayed_then_require_nonempty_rows_and_verified_policy(
    test_case: RoutePolicyTestCase,
) -> None:
    row: Row = {
        "baseline_statement": {"outcome": "shape_only"},
        "conversion": {
            "raises": {},
            "provenance": {"divergences": dict.fromkeys(test_case.notices, ["fn:ABS"])},
        },
        "overrides": [],
        "expected_divergence": None,
    }
    rules: Row = {
        "numeric_range": {"default": "allow", "failure": "loud"},
        "limited": {"default": "allow", "failure": "loud", "verified_uses": [["fn:SUM"]]},
        "current_time": {"default": "allow", "failure": "value"},
    }
    assert (
        _policy_gap(
            row=row,
            link={"program": {}},
            previous=None,
            observed=test_case.observation,
            rules=(rules, {}),
        )
        == test_case.expected_gap
    )


@pytest.mark.parametrize(
    "test_case",
    (
        RoutePolicyTestCase("unchanged notice", "rows", ("bounded dates",), None),
        RoutePolicyTestCase("missing notice", "rows", (), "changed_writer_notice"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_stepped_program_when_replayed_then_require_the_same_writer_policy(
    test_case: RoutePolicyTestCase,
) -> None:
    row: Row = {
        "baseline_statement": {"outcome": "matching"},
        "conversion": {"raises": {}, "provenance": {"divergences": {}}},
        "overrides": [],
        "expected_divergence": None,
    }
    notice: str = "temporal_range_raise"
    uses: Row = {notice: ["add", "make_date"]}
    rule: Row = {"default": "allow", "failure": "loud", "reason": "bounded dates"}
    previous: Row = {"warnings": uses, "notes": [rule["reason"]], "assumptions": []}
    target: Row = {
        "sql": "SELECT DATE(2024, 1, 1)",
        "profile": ROUTE_PROFILES[BIGQUERY],
        "setup": [],
    }
    report: Row = {
        **target,
        "converted": True,
        "refusals": [],
        "divergences": uses,
        "divergence_failures": {notice: "loud"},
        "notes": list(test_case.notices),
        "known_differences": [{"name": notice, "construct": op} for op in uses[notice]],
    }
    program: Row = {**target, "provenance": {"divergences": uses}}

    def gap(value: Row) -> str | None:
        return _policy_gap(
            row=row,
            link=setup_link(link={}, program=value),
            previous=previous,
            observed=test_case.observation,
            rules=({}, {notice: rule}),
        )

    assert gap(program) == "combined_policy_unproved"
    assert gap({**program, "policy_report": report}) == test_case.expected_gap
    with pytest.raises(InputMismatch, match="policy report"):
        gap({**program, "policy_report": {**report, "sql": "SELECT NULL"}})


@pytest.mark.parametrize(
    "test_case",
    (
        RouteRetirementTestCase("reviewed", expected_gap=None),
        RouteRetirementTestCase("unrecorded", recorded="allowed"),
        RouteRetirementTestCase("other case", ref="other"),
        RouteRetirementTestCase("other receipt", receipt="other"),
        RouteRetirementTestCase("missing previous program", bound=False),
        RouteRetirementTestCase("unbound observation", bound=False, rechecked=False),
        RouteRetirementTestCase("receipt not rechecked", rechecked=False),
        RouteRetirementTestCase("changed policy", failure="value"),
        RouteRetirementTestCase("changed original", previous="altered"),
        RouteRetirementTestCase("partial", retired=("range",)),
        RouteRetirementTestCase("still emitted", emitted=("range", "text")),
        RouteRetirementTestCase("altered fingerprint", suffix="x"),
    ),
    ids=lambda case: case.description,
)
def test_given_reviewed_retirement_when_replayed_then_require_exact_binding(
    test_case: RouteRetirementTestCase, monkeypatch: pytest.MonkeyPatch
) -> None:
    row: Row = {
        "ref": "example",
        "mode": "default",
        "hash": "source",
        "expected": {},
        "baseline_statement": {"outcome": "matching"},
        "conversion": {"raises": {}, "provenance": {"divergences": {}}},
        "overrides": [],
        "expected_divergence": None,
    }
    notices: Row = {"range": ["add"], "text": ["cast"]}
    previous: Row = {"sql": "old", "warnings": notices, "notes": ["bounded"], "assumptions": []}
    rules: tuple[Row, Row] = ({}, {"range": {"failure": "loud"}, "text": {"failure": "loud"}})
    target: Row = {"sql": "new", "profile": ROUTE_PROFILES[BIGQUERY], "setup": []}
    report: Row = {**target, "converted": True, "refusals": [], "divergences": {}}
    link: Row = setup_link(
        link={"receipt": {"sha256": "live", "rechecked": True}},
        program={**target, "provenance": {"divergences": {}}, "policy_report": report},
    )
    review: Row = {
        "retired": {k: notices[k] for k in test_case.retired},
        "key": retirement_key(row=row, link=link, previous=previous, rules=rules)
        + test_case.suffix,
    }
    monkeypatch.setitem(_notice_retirements(), test_case.ref, {test_case.recorded: [review]})
    row["ref"] = test_case.ref
    link["receipt"]["sha256"] = test_case.receipt
    link["receipt"]["rechecked"] = test_case.rechecked
    rules[1]["text"]["failure"] = test_case.failure
    previous["sql"] = test_case.previous
    report["divergences"] = {k: notices[k] for k in test_case.emitted}
    link["program"]["provenance"]["divergences"] = report["divergences"]
    gap: str | None = _policy_gap(
        row=row,
        link=link,
        previous={True: previous}.get(test_case.bound),
        observed="rows",
        rules=rules,
    )
    assert gap == test_case.expected_gap


@pytest.mark.parametrize(
    "test_case",
    (
        RouteOrderTestCase("reordered bag", "Bag", False, True),
        RouteOrderTestCase("ordered", "Ordered", False, False),
        RouteOrderTestCase("changed multiplicity", "Bag", None, False),
    ),
    ids=lambda case: case.description,
)
def test_given_repeated_rows_when_comparing_then_only_bag_order_is_ignored(
    test_case: RouteOrderTestCase,
) -> None:
    left: list[tuple] = [(None,), (False,), (False,)]
    right: list[tuple] = [(False,), (None,), (test_case.last,)]
    assert same_rows(order=test_case.order, left=left, right=right) == test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        RouteFormTestCase("empty only", "empty", "empty", "rows", "partial"),
        RouteFormTestCase("nonempty witness", "rows", "empty", "rows", "candidate"),
        RouteFormTestCase("unmet link", "rows", "writer_refused", "rows", "partial"),
        RouteFormTestCase("wrong obligation", "rows", "rows", "rejection", "partial"),
        RouteFormTestCase("matching error link", "rows", "matching_error", "rows", "candidate"),
        RouteFormTestCase("errors only", "matching_error", "matching_error", "rows", "partial"),
        RouteFormTestCase("error parity", "matching_error", "rows", "error", "candidate"),
        RouteFormTestCase("parse refusal", "matching_error", "rows", "rejection", "partial"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_met_obligation_when_composing_then_every_link_and_a_witness_are_required(
    test_case: RouteFormTestCase,
) -> None:
    obligation: Row = {
        "id": "o",
        "form": "f",
        "required": True,
        "kind": "type",
        "expects": test_case.expects,
        "cases": ["cases/a"],
    }
    index: Row = {
        "catalogue": [{"id": "f", "state": "matching", "statements": 2}],
        "states": {"o": "met"},
        "forms": {"a": ["f"], "b": ["f"]},
        "obligations": [obligation],
    }
    cases: dict[str, Row] = {"a": {"reason": test_case.first}, "b": {"reason": test_case.second}}
    assert route_forms(index=index, cases=cases)["f"]["state"] == test_case.expected_state


LITERAL_PARSE: str = (
    "SELECT (CASE WHEN {text} IS NULL THEN NULL ELSE list_transform([trim({text}, "
    "(' ' || chr(9) || chr(10)))], lambda number_trimmed: CASE WHEN regexp_matches(number_trimmed, "
    "'[eE]') THEN CAST(CAST('sqlbabel:100039#aaaaaaaaaaaa: Numeric value out of range' AS INTEGER) "
    "AS \"NULL\") ELSE CAST(CAST('sqlbabel:100038#bbbbbbbbbbbb: Numeric value is not recognized' "
    'AS INTEGER) AS "NULL") END)[1] END) AS "R"'
)
CONSTANT_TARGET: str = "SELECT CAST('12.35' AS DECIMAL(12,2)) AS `R`"


@pytest.mark.parametrize(
    "test_case",
    (
        RouteVectorTestCase("a literal text read as a constant", "'12.345'|", ("a" * 12, "b" * 12)),
        RouteVectorTestCase("a computed text", '"INPUT"."X"|', ()),
        RouteVectorTestCase("a target that can still raise", "'12.345'|RAISE_ERROR('x'), ", ()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_literal_number_parse_when_closing_sites_then_require_a_constant_target(
    test_case: RouteVectorTestCase,
) -> None:
    text, extra = test_case.value.split("|")
    target: str = CONSTANT_TARGET.replace("SELECT ", "SELECT " + extra)
    assert _text_parse_sites(sql=LITERAL_PARSE.format(text=text), target=target) == set(
        test_case.expected_sites
    )


@pytest.mark.parametrize(
    "test_case",
    (
        RouteStepTestCase("no steps", (), (), frozenset(), "candidate", ()),
        RouteStepTestCase(
            "every step proven",
            ("s.divide",),
            ("s.add",),
            frozenset({"s.add", "s.divide"}),
            "candidate",
            (),
        ),
        RouteStepTestCase(
            "a step unproven on a linked case without rows",
            (),
            ("s.divide", "s.add"),
            frozenset({"s.add"}),
            "partial",
            ("s.divide",),
        ),
        RouteStepTestCase(
            "no proofs at all",
            ("s.b",),
            ("s.a", "s.b"),
            frozenset(),
            "partial",
            ("s.a", "s.b"),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_step_sites_when_composing_then_only_forms_using_proven_steps_are_credited(
    test_case: RouteStepTestCase,
) -> None:
    obligation: Row = {
        "id": "o",
        "form": "f",
        "required": True,
        "kind": "type",
        "expects": "rows",
        "cases": ["cases/a"],
    }
    index: Row = {
        "catalogue": [{"id": "f", "state": "matching", "statements": 2}],
        "states": {"o": "met"},
        "forms": {"a": ["f"], "b": ["f"]},
        "obligations": [obligation],
    }
    cases: dict[str, Row] = {
        "a": {"reason": "rows", "steps": list(test_case.first_steps)},
        "b": {"reason": "empty", "steps": list(test_case.second_steps)},
    }
    form: Row = route_forms(index=index, cases=cases, proven=test_case.proven)["f"]
    assert form["state"] == test_case.expected_state, test_case.description
    assert tuple(form.get("unproven_steps", ())) == test_case.expected_unproven, (
        test_case.description
    )


@pytest.mark.parametrize(
    "test_case",
    (
        PrecisionWarningTestCase(
            "BigQuery allowed",
            "allowed",
            "bigquery",
            "m",
            "values_equal_different_precision_scale",
            True,
        ),
        PrecisionWarningTestCase(
            "BigQuery default",
            "default",
            "bigquery",
            "m",
            "values_equal_different_precision_scale",
            True,
        ),
        PrecisionWarningTestCase(
            "an unverified replay",
            "allowed",
            "bigquery",
            None,
            "values_equal_different_precision_scale",
            False,
        ),
        PrecisionWarningTestCase(
            "different values", "allowed", "bigquery", "m", "target_mismatch", False
        ),
        PrecisionWarningTestCase(
            "different values by default", "default", "bigquery", "m", "target_mismatch", False
        ),
        PrecisionWarningTestCase(
            "ClickHouse",
            "allowed",
            "clickhouse",
            "m",
            "values_equal_different_precision_scale",
            False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_bigquery_decimal_parameters_dropped_when_allowed_then_warn_once_by_policy(
    test_case: PrecisionWarningTestCase,
) -> None:
    warning: str | None = precision_warning(
        row={"mode": test_case.mode},
        link={"writer": {"target": test_case.target}},
        middle=test_case.middle,
        observed=test_case.observed,
    )
    assert (warning is not None) is test_case.expected_warned, test_case.description
    assert warning is None or "NUMERIC has precision 38 and scale 9" in warning


@pytest.mark.parametrize(
    "test_case",
    (
        PrecisionWarningTestCase(
            "empty BigQuery result",
            "allowed",
            "bigquery",
            "m",
            "values_equal_different_precision_scale",
            True,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_empty_precision_warning_when_allowed_then_it_is_not_a_row_witness(
    test_case: PrecisionWarningTestCase,
) -> None:
    warning, outcome = disclosed(
        row={"mode": test_case.mode, "expected": {"row_count": 0}},
        link={"writer": {"target": test_case.target}},
        receipt={},
        middle=test_case.middle,
        observed=test_case.observed,
    )
    assert (warning is not None) is test_case.expected_warned
    assert outcome == "empty"


SPELLING: tuple[str, ...] = ("duckdb.quoted_identifier", "duckdb.type")
DIVIDE: tuple[str, ...] = ("s.divide(number(10,2),number(5,0))",)


@pytest.mark.parametrize(
    "test_case",
    (
        CastSiteTestCase("only muted input", "x", "stepped"),
        CastSiteTestCase("unmarked sibling", "x = CAST(100 AS DECIMAL(3,0))", "emulated"),
        CastSiteTestCase(
            "shadowed fixture",
            "(WITH input AS (SELECT CAST(100 AS DECIMAL(3,0)) AS y) SELECT y FROM input)",
            "emulated",
        ),
        CastSiteTestCase("postfix", "x::VARCHAR", "emulated"),
        CastSiteTestCase("text", "'CAST(x AS INTEGER)'", "stepped"),
        CastSiteTestCase(
            "operand", "sqlbabel_step('snowflake.one_digit', TRY_CAST(x AS INTEGER))", "emulated"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_stepped_comparison_when_a_cast_is_unmarked_then_deny_step_credit(
    test_case: CastSiteTestCase,
) -> None:
    step: str = "snowflake.one_digit"
    comparison: str = f"x = sqlbabel_step('{step}', 1)"
    fixture: str = "WITH input AS (SELECT CAST(7 AS INTEGER) AS x)"
    with duckdb.connect() as db:
        sql: str = f"{fixture} SELECT {comparison}, {test_case.expression} FROM input"
        case: Row = {
            "steps": [step],
            "blocks": ["duckdb.cast"],
            "uncovered_cast": uncovered_cast(connection=db, sql=sql, steps={step}),
        }
        assert (
            credit(linked={"a"}, cases={"a": case}, blocks={step: "duckdb.cast"})
            == test_case.expected_credit
        )
        wrapped: str = f'SELECT * REPLACE (x AS x) FROM ({sql}) AS "_sqlbabel_output"'
        assert uncovered_cast(connection=db, sql=wrapped, steps={step}) == case["uncovered_cast"]
        ordered: str = f'SELECT * FROM ({sql}) AS "_SET" ORDER BY 1'
        assert uncovered_cast(connection=db, sql=ordered, steps={step}) == case["uncovered_cast"]


@pytest.mark.parametrize(
    "test_case",
    (
        RouteCreditTestCase("only DuckDB spelling", (SPELLING, ()), ((), ()), "native"),
        RouteCreditTestCase(
            "a typed step call carries its block",
            (("duckdb.exact_decimal_divide", *SPELLING), DIVIDE),
            ((), ()),
            "stepped",
        ),
        RouteCreditTestCase(
            "a step's block without the case calling it",
            (("duckdb.exact_decimal_divide",), ()),
            ((), ()),
            "emulated",
        ),
        RouteCreditTestCase(
            "one linked case still emulates",
            (("duckdb.exact_decimal_divide",), DIVIDE),
            (("duckdb.cast",), ()),
            "emulated",
        ),
        RouteCreditTestCase(
            "a closed script records no blocks but is not native",
            (SPELLING, ()),
            ((), ()),
            "emulated",
            scripted=True,
        ),
        RouteCreditTestCase(
            "a block beside the stepped one",
            (("duckdb.exact_decimal_divide", "duckdb.list_median"), DIVIDE),
            ((), ()),
            "emulated",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_case_blocks_when_composing_then_forms_say_whether_steps_carry_their_meaning(
    test_case: RouteCreditTestCase,
) -> None:
    index: Row = {
        "catalogue": [{"id": "f", "state": "matching", "statements": 2}],
        "states": {},
        "forms": {"a": ["f"], "b": ["f"]},
        "obligations": [],
    }
    cases: dict[str, Row] = {
        ref: {
            "reason": "rows",
            "blocks": list(blocks),
            "steps": list(steps),
            "scripted": test_case.scripted and ref == "b",
        }
        for ref, (blocks, steps) in (("a", test_case.first), ("b", test_case.second))
    }
    form: Row = route_forms(
        index=index,
        cases=cases,
        proven=frozenset(DIVIDE),
        blocks={"s.divide": "duckdb.exact_decimal_divide"},
    )["f"]
    assert form["credit"] == test_case.expected_credit, test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        ScriptedTestCase("no setup", {"setup": [], "python": None}, False),
        ScriptedTestCase(
            "the H3 load and helper macros",
            {
                "setup": [
                    "SET autoinstall_known_extensions = false; LOAD h3",
                    "CREATE SCHEMA IF NOT EXISTS sqlbabel",
                    "CREATE OR REPLACE MACRO sqlbabel.f(x) AS x",
                ]
            },
            False,
        ),
        ScriptedTestCase("a table the query reads", {"setup": ["CREATE TABLE t (a INT)"]}, True),
        ScriptedTestCase("a statement script", {"setup": [], "statements": ["SELECT 1"]}, True),
        ScriptedTestCase("Python", {"setup": [], "python": "def f(): pass"}, True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_conversion_when_classing_credit_then_only_scripts_count_as_scripted(
    test_case: ScriptedTestCase,
) -> None:
    assert scripted(test_case.conversion) is test_case.expected_scripted, test_case.description


SEQUENCE_STEP: str = "snowflake.catalogue_sequence"
SEQUENCE_SETUP: tuple[str, ...] = ('CREATE SEQUENCE "IDS" START 13 INCREMENT 3',)
SEQUENCE_READ: str = "SELECT start_value FROM duckdb_sequences() WHERE sequence_name = 'IDS'"


@pytest.mark.parametrize(
    "test_case",
    (
        CatalogueStepTestCase(
            "bound read", SEQUENCE_STEP, SEQUENCE_SETUP, SEQUENCE_READ, "stepped"
        ),
        CatalogueStepTestCase(
            "unlisted family",
            "snowflake.catalogue_other",
            SEQUENCE_SETUP,
            SEQUENCE_READ,
            "emulated",
        ),
        CatalogueStepTestCase(
            "mutated setup",
            SEQUENCE_STEP,
            ('CREATE SEQUENCE "IDS" START 13 INCREMENT 4',),
            SEQUENCE_READ,
            "emulated",
        ),
        CatalogueStepTestCase(
            "read skips setup", SEQUENCE_STEP, SEQUENCE_SETUP, "SELECT 13", "emulated"
        ),
        CatalogueStepTestCase("missing setup", SEQUENCE_STEP, (), SEQUENCE_READ, "emulated"),
        CatalogueStepTestCase(
            "refused companion",
            SEQUENCE_STEP,
            SEQUENCE_SETUP,
            SEQUENCE_READ,
            "emulated",
            steps=("s.text",),
        ),
        CatalogueStepTestCase(
            "source skips setup",
            SEQUENCE_STEP,
            SEQUENCE_SETUP,
            SEQUENCE_READ,
            "emulated",
            source_sql="SELECT 13",
        ),
        CatalogueStepTestCase(
            "changed receipt",
            SEQUENCE_STEP,
            SEQUENCE_SETUP,
            SEQUENCE_READ,
            "emulated",
            receipt="other",
        ),
        CatalogueStepTestCase(
            "unverified receipt",
            SEQUENCE_STEP,
            SEQUENCE_SETUP,
            SEQUENCE_READ,
            "emulated",
            rechecked=False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_catalogue_proof_when_reading_then_only_its_program_is_stepped(
    test_case: CatalogueStepTestCase,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    program: Row = {
        "profile": ROUTE_PROFILES[CLICKHOUSE],
        "sql": "SELECT 13 AS start_value",
        "setup": [],
        "closed_setup": list(test_case.setup),
        "catalogue_step": test_case.step,
    }
    proof: str = json.dumps(
        {
            "source_setup": list(SEQUENCE_SETUP),
            "source_sql": "SHOW SEQUENCES LIKE 'IDS'",
            "setup": list(SEQUENCE_SETUP),
            "read": SEQUENCE_READ,
            "profile": program["profile"],
            "writer": program["sql"],
            "receipt": "observation",
        },
        sort_keys=True,
        separators=(",", ":"),
    )
    writer: Path = tmp_path / "steps" / CLICKHOUSE
    path: Path = writer / test_case.step
    path.mkdir(parents=True)
    (writer / "refusals.toml").write_text('[[refusal]]\nstep = "s.text"\n')
    (path / "inputs.jsonl").write_text(json.dumps([proof]) + "\n")
    (path / "receipt.json").write_text(
        json.dumps(
            {
                "step": test_case.step,
                "writer": CLICKHOUSE,
                "inputs_sha256": inputs.digest(path / "inputs.jsonl"),
            }
        )
    )
    monkeypatch.setattr(inputs, "pinned_snapshot", lambda **_: tmp_path)
    monkeypatch.setattr(inputs, "step_blocks", lambda: {test_case.step: "duckdb.catalogue"})
    pins: Row = {"steps": {}}
    source: Row = {"setup": list(test_case.setup), "sql": test_case.read, "steps": test_case.steps}
    step: str | None = catalogue_step(
        row={
            "conversion": source,
            "hash": "source",
            "source_setup": list(SEQUENCE_SETUP),
            "source_sql": test_case.source_sql,
        },
        program=program,
        receipt={
            "rechecked": test_case.rechecked,
            "sha256": test_case.receipt,
            SUPPLEMENT: {
                "source": "source",
                "target": CLICKHOUSE,
                "statement_sha256": "statement",
            },
        },
        proofs=inputs.catalogue_proofs(pins=pins, target=CLICKHOUSE),
        positive=inputs.proven_steps(pins=pins, target=CLICKHOUSE, include_refusals=False),
    )
    case: Row = {"scripted": True, "steps": [test_case.step], "catalogue_step": step}
    assert (
        credit(linked={"a"}, cases={"a": case}, blocks={test_case.step: "duckdb.catalogue"})
        == test_case.expected_credit
    )


@pytest.mark.parametrize(
    "test_case",
    (
        MetricPairTestCase("matched mutation", "stepped"),
        MetricPairTestCase("foreign form", "emulated", form="sf.functions.dmf-max"),
        MetricPairTestCase("refused mutation", "emulated", reason="refused"),
        MetricPairTestCase("missing cast partner", "emulated", partner="absent"),
        MetricPairTestCase("fixed result", "emulated", value=1),
        MetricPairTestCase("same input", "emulated", cells=1),
    ),
    ids=lambda case: case.description,
)
def test_given_metric_proofs_when_scoring_then_require_one_matched_pair_for_every_site(
    test_case: MetricPairTestCase,
) -> None:
    blocks: dict[str, str] = {
        "snowflake.metric_projection": "duckdb.projection",
        "snowflake.metric_min": "duckdb.aggregate",
        "snowflake.metric_result_cast": "duckdb.cast",
    }
    common: Row = {"steps": tuple(blocks), "operation": "MIN", "type": "NUMBER(12,2)"}
    original: Row = {**common, "id": "a", "sql": "SELECT 1", "input": [1], "value": 1}
    mutation: Row = {
        **common,
        "id": "b",
        "sql": "SELECT 3",
        "input": [test_case.cells],
        "value": test_case.value,
    }
    proofs: dict[str, dict[str, set[str]]] = {step: {"a": {"b"}} for step in blocks}
    proofs["snowflake.metric_result_cast"]["a"] = {test_case.partner}
    cases: dict[tuple[str, str], Row] = bind_metrics(
        cases={
            ("default", "a"): {"reason": "rows", "scripted": True, "blocks": ["duckdb.cast"]},
            ("default", "b"): {"reason": test_case.reason},
        },
        witnesses={("default", "a"): original, ("default", "b"): mutation},
        proofs=proofs,
    )
    assert (
        credit(linked={"a"}, cases={"a": cases["default", "a"]}, blocks=blocks, form=test_case.form)
        == test_case.expected_credit
    )

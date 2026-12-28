//! Databricks conversion of the reader's H3 reads into native H3 calls.

use sqlbabel_blocks::h3::main::h3_polygon_cells::h3_polygon_cells;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial::constants::POLYGON_GUARD;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::MetricTestCase;

#[test]
fn given_the_readers_h3_setup_when_converting_h3_reads_then_databricks_calls_native_h3() {
    let load = || Some("SET autoinstall_known_extensions = false; LOAD h3;\n".to_owned());
    let pair = "list_transform([[CAST(37.5 AS DOUBLE), CAST(-200.0 AS DOUBLE)]], \
                lambda p: h3_latlng_to_cell(p[1], p[2], 9)::DECIMAL(18,0))[1]";
    let polygon = h3_polygon_cells(
        ("'POLYGON((0 0,0.0001 0,0 0.0001,0 0))'", "16"),
        (false, false, "false"),
        (&raised(POLYGON_GUARD), "NULL", "NULL"),
    );
    let test_cases = [
        MetricTestCase {
            description: "a plain TRY polygon returns NULL for an invalid resolution",
            setup: load(),
            query: format!("SELECT {polygon} AS cells"),
            expected_sql: Some("> 15 THEN NULL"),
        },
        MetricTestCase {
            description: "the setup is dropped and the longitude comes first",
            setup: load(),
            query: format!("SELECT {pair} AS r"),
            expected_sql: Some(
                "H3_LONGLATASH3(CASE WHEN ABS(TRY_ELEMENT_AT(`p`, CASE WHEN CAST('2' AS INT) BETWEEN",
            ),
        },
        MetricTestCase {
            description: "a longitude outside [-180, 180] is wrapped onto the globe",
            setup: load(),
            query: format!("SELECT {pair} AS r"),
            expected_sql: Some("- 360 * ROUND("),
        },
        MetricTestCase {
            description: "the resolution reads the index bits, which an invalid cell also carries",
            setup: None,
            query: "SELECT h3_get_resolution(CAST(1 AS BIGINT)) AS r".to_owned(),
            expected_sql: Some(
                "CAST(SHIFTRIGHT(CAST(CAST('1' AS INT) AS BIGINT), 52) & 15 AS INT)",
            ),
        },
        MetricTestCase {
            description: "a whole decimal reads as BIGINT or NULL",
            setup: None,
            query: "SELECT try_cast(CAST(5 AS DECIMAL(38,0)) AS BIGINT) AS r".to_owned(),
            expected_sql: Some("TRY_CAST(CAST(CAST('5' AS INT) AS DECIMAL(38,0)) AS BIGINT)"),
        },
        MetricTestCase {
            description: "a fractional decimal is not a whole value",
            setup: None,
            query: "SELECT try_cast(CAST(5 AS DECIMAL(9,2)) AS BIGINT) AS r".to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "grid distances fit eighteen digits",
            setup: None,
            query:
                "SELECT h3_grid_distance(CAST(1 AS BIGINT), CAST(2 AS BIGINT))::DECIMAL(18,0) AS r"
                    .to_owned(),
            expected_sql: Some("AS DECIMAL(18,0))"),
        },
        MetricTestCase {
            description: "any other BIGINT may not",
            setup: None,
            query: "SELECT CAST(1 AS BIGINT)::DECIMAL(18,0) AS r".to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "only plain numerals parse to the same doubles",
            setup: None,
            query: "SELECT regexp_extract_all('1 2', '[0-9a-z.]+')::DOUBLE[] AS r".to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a checked integer VARIANT among the cells waits for named steps",
            setup: Some(format!("{};\n", helper_statements(&["sqlbabel.json_checked_v7("]).join(";\n"))),
            query: r#"WITH "INPUT" AS ( SELECT CAST(1 AS DECIMAL(1, 0)) AS "ORDINAL", CAST(617700169957507071 AS DECIMAL(38, 0)) AS "C" ) SELECT list_transform( [ struct_pack( v := CAST( sqlbabel.json_checked_v7( '#228eb311b2cd', CAST(CAST("INPUT"."C" AS VARCHAR) AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'] ) AS JSON ), a := CAST( list_transform( [ [ list_transform( [ list_transform( ["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST( CAST( 'sqlbabel:100046#22a1720313ac: H3 index outside signed 64-bit range' AS INTEGER ) AS "NULL" ) ELSE try_cast(n AS BIGINT) END )[1] ], lambda c: IF( c IS NULL OR h3_is_valid_cell(c), c, CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") ) )[1], CAST(2 AS DECIMAL(1, 0)) ] ], lambda p: CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL WHEN p[2] < 0 THEN CAST( CAST( 'sqlbabel:100412#44d0ac0326e7: Negative H3 radius' AS INTEGER ) AS "NULL" ) WHEN p[2] > 2 THEN CAST( CAST('Unproven H3 grid traversal' AS INTEGER) AS "NULL" ) ELSE to_json( h3_grid_disk(p[1]::BIGINT, p[2]::INTEGER) ) END )[1] AS JSON ) ) ], lambda p: ( CASE WHEN p['a'] IS NULL OR p['v'] IS NULL THEN NULL WHEN json_type(p['a']) <> 'ARRAY' THEN CAST( CAST( CAST( 'json_fidelity#612699347e08: ARRAY_CONTAINS of a value other than an array' AS INTEGER ) AS "NULL" ) AS BOOLEAN ) WHEN json_type(p['v']) IN ('OBJECT', 'ARRAY', 'DOUBLE') OR list_bool_or( list_transform( json_extract(p['a'], '$[*]'), lambda e: json_type(e) = 'DOUBLE' AND NOT regexp_full_match(CAST(e AS VARCHAR), '-?[0-9]+\.[0-9]*[1-9]') ) ) THEN CAST( CAST( CAST( 'json_fidelity#612699347e08: ARRAY_CONTAINS comparing decimal or nested values' AS INTEGER ) AS "NULL" ) AS BOOLEAN ) ELSE list_contains( CAST(json_extract(p['a'], '$[*]') AS VARCHAR[]), CAST(p['v'] AS VARCHAR) ) END ) )[1] AS "SELF" FROM "INPUT""#.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a parent read is Databricks' H3_TOPARENT behind the reader's guards",
            setup: None,
            query: r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", CAST(617700169957507071 AS DECIMAL(38,0)) AS "C") SELECT list_transform([list_transform(["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST(CAST('sqlbabel:100046#6b8ef89241c2: H3 index outside signed 64-bit range' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 7 > ((c >> 52) & 15) THEN CAST(CAST('sqlbabel:100415#8db7299254f7: Invalid H3 target resolution' AS INTEGER) AS "NULL") ELSE ((c & ~(15::BIGINT << 52)) | (7::BIGINT << 52) | ((1::BIGINT << (45 - 3*7)) - 1))::DECIMAL(18,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "P" FROM "INPUT""#.to_owned(),
            expected_sql: Some(
                "WHEN 7 > H3_RESOLUTION(c) THEN RAISE_ERROR('sqlbabel:100415#",
            ),
        },
        MetricTestCase {
            description: "a text parent beyond the finest level raises before reading the parent",
            setup: None,
            query: r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '89283082803ffff' AS "C") SELECT list_transform([list_transform(["INPUT"."C"], lambda s: CASE WHEN s IS NULL THEN NULL WHEN length(s) < 15 THEN 0 WHEN regexp_full_match(s,'[0-9a-fA-F]{15}') THEN ('0x' || s)::BIGINT ELSE CAST(CAST('Expected a canonical H3 cell spelling' AS INTEGER) AS "NULL") END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 16 > ((c >> 52) & 15) THEN CAST(CAST('sqlbabel:100415#1cc757593376: Invalid H3 target resolution' AS INTEGER) AS "NULL") ELSE lower(hex(((c & ~(15::BIGINT << 52)) | (15::BIGINT << 52) | ((1::BIGINT << (45 - 3*15)) - 1)))) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "P" FROM "INPUT""#.to_owned(),
            expected_sql: Some(
                ": Invalid H3 target resolution') ELSE LOWER(HEX(H3_TOPARENT(c, 15))) END)[0]",
            ),
        },
        MetricTestCase {
            description: "a child count is the size of Databricks' H3_TOCHILDREN behind the reader's guards",
            setup: None,
            query: r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", CAST(617700169957507071 AS DECIMAL(38,0)) AS "C") SELECT list_transform([list_transform(["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST(CAST('sqlbabel:100046#2d4255c05b3e: H3 index outside signed 64-bit range' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 9 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#4f8c88c06e90: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 9-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE (CASE 9-((c >> 52) & 15) WHEN 0 THEN 1 WHEN 1 THEN IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R9", list_transform([list_transform(["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST(CAST('sqlbabel:100046#7fbf29e8a039: H3 index outside signed 64-bit range' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 10 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#a25ac0e8b3d0: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 10-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE (CASE 10-((c >> 52) & 15) WHEN 0 THEN 1 WHEN 1 THEN IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R10", list_transform([list_transform(["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST(CAST('sqlbabel:100046#a9dd950a607d: H3 index outside signed 64-bit range' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 11 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#cc05aa0a73b2: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 11-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE (CASE 11-((c >> 52) & 15) WHEN 0 THEN 1 WHEN 1 THEN IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R11", list_transform([list_transform(["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST(CAST('sqlbabel:100046#90ee88b23520: H3 index outside signed 64-bit range' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 10 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#6ec677b221eb: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 10-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE list_transform([622203769584648191::BIGINT], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) AND ((c >> 52) & 15) = 10 END)[1])[1] AND ((622203769584648191::BIGINT & ~(15::BIGINT << 52)) | (((c >> 52) & 15)::BIGINT << 52) | ((1::BIGINT << (45 - 3*((c >> 52) & 15))) - 1)) = c END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "CENTRE" FROM "INPUT""#.to_owned(),
            expected_sql: Some("ELSE CAST(SIZE(H3_TOCHILDREN(c, 11)) AS DECIMAL(9,0)) END)[0]"),
        },
        MetricTestCase {
            description: "a child membership test searches H3_TOCHILDREN for the literal cell",
            setup: None,
            query: r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '89283082803ffff' AS "C") SELECT list_transform([list_transform(["INPUT"."C"], lambda s: CASE WHEN s IS NULL THEN NULL WHEN length(s) < 15 THEN 0 WHEN regexp_full_match(s,'[0-9a-fA-F]{15}') THEN ('0x' || s)::BIGINT ELSE CAST(CAST('Expected a canonical H3 cell spelling' AS INTEGER) AS "NULL") END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 9 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#6ebb05ef8da8: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 9-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE (CASE 9-((c >> 52) & 15) WHEN 0 THEN 1 WHEN 1 THEN IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R9", list_transform([list_transform(["INPUT"."C"], lambda s: CASE WHEN s IS NULL THEN NULL WHEN length(s) < 15 THEN 0 WHEN regexp_full_match(s,'[0-9a-fA-F]{15}') THEN ('0x' || s)::BIGINT ELSE CAST(CAST('Expected a canonical H3 cell spelling' AS INTEGER) AS "NULL") END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 10 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#cc130823ea02: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 10-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE (CASE 10-((c >> 52) & 15) WHEN 0 THEN 1 WHEN 1 THEN IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R10", list_transform([list_transform(["INPUT"."C"], lambda s: CASE WHEN s IS NULL THEN NULL WHEN length(s) < 15 THEN 0 WHEN regexp_full_match(s,'[0-9a-fA-F]{15}') THEN ('0x' || s)::BIGINT ELSE CAST(CAST('Expected a canonical H3 cell spelling' AS INTEGER) AS "NULL") END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 11 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#1adace7ada99: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 11-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE (CASE 11-((c >> 52) & 15) WHEN 0 THEN 1 WHEN 1 THEN IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R11", list_transform([list_transform(["INPUT"."C"], lambda s: CASE WHEN s IS NULL THEN NULL WHEN length(s) < 15 THEN 0 WHEN regexp_full_match(s,'[0-9a-fA-F]{15}') THEN ('0x' || s)::BIGINT ELSE CAST(CAST('Expected a canonical H3 cell spelling' AS INTEGER) AS "NULL") END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 10 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#ba438d4585fe: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 10-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE list_transform([622203769584648191::BIGINT], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) AND ((c >> 52) & 15) = 10 END)[1])[1] AND ((622203769584648191::BIGINT & ~(15::BIGINT << 52)) | (((c >> 52) & 15)::BIGINT << 52) | ((1::BIGINT << (45 - 3*((c >> 52) & 15))) - 1)) = c END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "CENTRE" FROM "INPUT""#.to_owned(),
            expected_sql: Some("ELSE ARRAY_CONTAINS(H3_TOCHILDREN(c, 10), "),
        },
        MetricTestCase {
            description: "children beyond every level are a VARIANT that only raises",
            setup: None,
            query: r#"CREATE SCHEMA IF NOT EXISTS sqlbabel;
CREATE OR REPLACE MACRO sqlbabel.json_escaped_v1(babel_text) AS (CASE WHEN strpos(babel_text, '\u00') = 0 AND strpos(babel_text, chr(127)) = 0 THEN babel_text ELSE replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(babel_text, chr(127), '\u007f'), '\\', chr(1)), '\u000A', '\u000a'), '\u000B', '\u000b'), '\u000C', '\u000c'), '\u000D', '\u000d'), '\u000E', '\u000e'), '\u000F', '\u000f'), '\u001A', '\u001a'), '\u001B', '\u001b'), '\u001C', '\u001c'), '\u001D', '\u001d'), '\u001E', '\u001e'), '\u001F', '\u001f'), chr(1), '\\') END);
CREATE OR REPLACE MACRO sqlbabel.variant_json_text_v2(babel_site, babel_value) AS list_transform([CAST(babel_value AS JSON)], lambda json_value: (CASE WHEN json_value IS NULL THEN NULL WHEN json_type(json_value) NOT IN ('OBJECT', 'ARRAY', 'VARCHAR') THEN CAST(json_value AS VARCHAR) ELSE list_transform([list_transform([struct_pack(text := CAST(json_value AS VARCHAR), unsorted := list_transform([CAST(json_value AS JSON)], lambda json_root: coalesce(len(list_filter(list_prepend(json_root, json_extract(json_root, '$..*')), lambda o: json_type(o) = 'OBJECT' AND json_keys(o) <> list_sort(json_keys(o)))) > 0, false))[1])], lambda json_written: (CASE WHEN NOT json_written['unsorted'] THEN json_written['text'] ELSE list_transform([CAST(CAST(CAST(json_value AS VARIANT) AS JSON) AS VARCHAR)], lambda json_resorted: (CASE WHEN list_sort(regexp_extract_all(regexp_replace(json_resorted, '"(?:[^"\\]|\\.)*"', '""', 'g'), '-?[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?')) <> list_sort(regexp_extract_all(regexp_replace(json_written['text'], '"(?:[^"\\]|\\.)*"', '""', 'g'), '-?[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?')) THEN CAST(CAST(CAST('json_fidelity' || babel_site || ': an object whose keys DuckDB could sort only by rewriting a number' AS INTEGER) AS "NULL") AS VARCHAR) ELSE json_resorted END))[1] END))[1]], lambda json_chosen: sqlbabel.json_escaped_v1(json_chosen))[1] END))[1];
SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#baf86beebbda', "R") AS JSON) AS "R") FROM (WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", CAST(617700169957507071 AS DECIMAL(38,0)) AS "C") SELECT list_transform([list_transform(["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST(CAST('sqlbabel:100046#77b506133b1e: H3 index outside signed 64-bit range' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CAST(CAST(CAST('sqlbabel:100415#99dd1b134e53: Invalid H3 target resolution' AS INTEGER) AS "NULL") AS JSON) ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R" FROM "INPUT") AS "_sqlbabel_output""#.to_owned(),
            expected_sql: Some("ELSE CAST(RAISE_ERROR('sqlbabel:100415#"),
        },
    ];
    for test_case in test_cases {
        let program = format!("{}{}", test_case.setup.unwrap_or_default(), test_case.query);
        let actual = analyze_databricks(&program).ok().map(|result| result.sql);
        assert_eq!(
            actual.as_deref().map(|sql| test_case
                .expected_sql
                .is_some_and(|expected| sql.contains(expected))),
            test_case.expected_sql.map(|_| true),
            "{}: {:?}",
            test_case.description,
            actual
        );
    }
}

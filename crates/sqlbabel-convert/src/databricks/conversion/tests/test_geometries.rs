//! Databricks GEOMETRY and GEOGRAPHY functions, converted to DuckDB's core GEOMETRY, and the ones refused.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::models::DatabricksType;
use crate::databricks::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES \
     (1, CAST(st_geomfromtext('POINT(1 2)') AS GEOMETRY(0)), CAST(st_geogfromtext('POINT(1 2)') AS GEOGRAPHY(4326)), \
     CAST('POINT(1 2)' AS STRING), CAST(NULL AS BINARY)) AS input(ordinal, g, h, s, b)) ";

#[test]
fn given_geometry_functions_when_converted_then_duckdb_reads_and_writes_the_recorded_shapes() {
    let test_cases = [
        ConvertTestCase {
            description: "ST_ASTEXT and ST_ASWKT write WKT as Databricks lays it out, each MULTIPOINT point in parentheses, coordinates of exponent 6 to 15 in scientific notation, raising for a shape or a coordinate's text no recording shows",
            query: "SELECT st_astext(g) AS a, st_aswkt(h) AS b FROM input",
            expected_sql: &[
                "'(POINT|LINESTRING|POLYGON|MULTIPOINT|GEOMETRYCOLLECTION) \\(', '\\1(', 'g')",
                "THEN replace('MULTIPOINT((' || replace(substr(geo_text, 12, length(geo_text) - 12), ',', '),(') || '))', '(EMPTY)', 'EMPTY')",
                "CASE WHEN regexp_full_match(geo_number, '-?0|-?[1-9][0-9]{0,5}(\\.[0-9]+)?|-?0\\.0{0,3}[1-9][0-9]*|",
                "WHEN regexp_full_match(geo_number, '-?[1-9][0-9]{6,15}(\\.[0-9]+)?')",
                "|| 'e+' || lpad(CAST(length(regexp_extract(geo_number, '[0-9]+')) - 1 AS VARCHAR), 2, '0'))[1]",
                "ELSE CAST(error('no recording shows how Databricks writes this coordinate') AS VARCHAR) END",
                "regexp_full_match(ST_AsText(geo_shape), 'POLYGON \\(\\(([^ (),]+ [^ (),]+, ){3,}[^ (),]+ [^ (),]+\\)(, \\(([^ (),]+ [^ (),]+, ){3,}[^ (),]+ [^ (),]+\\))*\\)')",
                "ELSE CAST(error('no recording shows how Databricks reads this shape') AS VARCHAR) END)[1]",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::String],
        },
        ConvertTestCase {
            description: "ST_GEOMFROMTEXT rejects text beginning with no WKT word, reads text laid out as its shape is with coordinates equal in value, raises otherwise, and its result raises unless NULL",
            query: "SELECT st_geomfromtext(s) AS g FROM input",
            expected_sql: &[
                "WHEN (geo_source = '' OR (NOT regexp_matches(geo_source, '^\\s') AND NOT regexp_matches(upper(geo_source), '^(POINT|",
                "THEN CAST(error('argument rejected: the text is no WKT shape') AS GEOMETRY)",
                "regexp_replace(upper(regexp_replace(regexp_replace(geo_source, ' +', ' ', 'g'), ' *([(),]) *', '\\1', 'g')), '-?([0-9]+\\.?[0-9]*|\\.[0-9]+)([eE][-+]?[0-9]+)?', '#', 'g')",
                "lambda geo_number: TRY_CAST(geo_number AS DOUBLE))",
                "error('no recording shows how Databricks returns a GEOMETRY or GEOGRAPHY value')",
            ],
            expected_types: &[DatabricksType::Geometry(Some(0))],
        },
        ConvertTestCase {
            description: "ST_GEOGFROMTEXT raises for a coordinate past longitude 180 or latitude 90",
            query: "SELECT st_astext(st_geogfromtext(s)) AS t FROM input",
            expected_sql: &[
                "abs(CAST(geo_coordinate AS DOUBLE)) > CASE WHEN geo_position % 2 = 1 THEN 180 ELSE 90 END",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "ST_GEOMFROMWKB rejects bytes too short for a header or of an unknown byte order, and reads only a shape's own little-endian WKB",
            query: "SELECT st_astext(st_geomfromwkb(b)) AS t FROM input",
            expected_sql: &[
                "(octet_length(geo_source) < 5 OR left(hex(geo_source), 2) NOT IN ('00', '01'))",
                "ST_AsWKB(TRY(ST_GeomFromWKB(geo_source))) = geo_source",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "the GEOGRAPHY readers type their result GEOGRAPHY(4326), or GEOGRAPHY(ANY) for TO_GEOGRAPHY and TRY_TO_GEOGRAPHY, and raise past longitude 180 or latitude 90",
            query: "SELECT st_geogfromwkb(b) AS w, st_geogfromgeojson(s) AS j, to_geography(s) AS t, try_to_geography(b) AS y FROM input",
            expected_sql: &[
                "ST_AsWKB(TRY(ST_GeomFromWKB(geo_source))) = geo_source",
                "'SRID=4326;' || replace(replace(ST_AsText(",
                "abs(CAST(geo_coordinate AS DOUBLE)) > CASE WHEN geo_position % 2 = 1 THEN 180 ELSE 90 END",
            ],
            expected_types: &[
                DatabricksType::Geography(Some(4326)),
                DatabricksType::Geography(Some(4326)),
                DatabricksType::Geography(None),
                DatabricksType::Geography(None),
            ],
        },
        ConvertTestCase {
            description: "ST_ASBINARY writes WKB, and ST_ASGEOJSON DuckDB's GeoJSON, a MULTIPOINT's empty points as [], with each number written as ST_ASTEXT writes the coordinate",
            query: "SELECT st_asbinary(g) AS w, st_asgeojson(h) AS j FROM input",
            expected_sql: &[
                "THEN ST_AsWKB(geo_shape)",
                "CASE WHEN geo_text = 'EMPTY' THEN '[]' ELSE '[' || replace(geo_text, ' ', ',') || ']' END), ',') || ']}' \
                 ELSE CAST(ST_AsGeoJSON(geo_shape) AS VARCHAR) END), '-?[0-9][0-9.]*(e[-+]?[0-9]+)?'), \
                 lambda geo_part, geo_index: geo_part || coalesce(geo_numbers[geo_index], '')), ''))[1]",
                "error('no recording shows how Databricks writes this coordinate')",
            ],
            expected_types: &[DatabricksType::Binary, DatabricksType::String],
        },
        ConvertTestCase {
            description: "ST_SRID is the SRID the column's type fixes",
            query: "SELECT st_srid(g) AS a, st_srid(h) AS b FROM input",
            expected_sql: &["CAST(0 AS INTEGER)", "CAST(4326 AS INTEGER)"],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "ST_SRID of what TO_GEOMETRY reads is the recorded EWKT prefix's SRID, 0 for WKT or WKB and 4326 for GeoJSON; TO_GEOMETRY reads WKT behind that prefix",
            query: "SELECT st_srid(to_geometry(s)) AS a, st_astext(try_to_geometry(s)) AS t, st_srid(try_to_geometry(b)) AS c FROM input",
            expected_sql: &[
                "THEN CAST(regexp_extract(geo_source, '^SRID=(4326|3857);', 1) AS INTEGER) WHEN",
                "THEN 0 ELSE 4326 END)[1] AS INTEGER) END)",
                "TRY_CAST(regexp_replace(geo_source, '^SRID=(4326|3857);', '') AS GEOMETRY)",
                "ELSE CAST(0 AS INTEGER) END)",
            ],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::String,
                DatabricksType::Int,
            ],
        },
        ConvertTestCase {
            description: "ST_GEOMFROMGEOJSON reads GeoJSON whose type and coordinates match its shape's, in members in any order, past a Point's own bbox, the EPSG:4326 crs and empty properties, and rejects the Points Databricks was recorded rejecting",
            query: "SELECT st_astext(st_geomfromgeojson(s)) AS t FROM input",
            expected_sql: &[
                "NOT list_has_any(json_keys((CASE WHEN json_valid(geo_source) THEN geo_source ELSE '{}' END)), ['geometries', 'geometry', 'features'])",
                "= '[#,#,#,#]' AND list_transform(regexp_extract_all(CAST(json_extract((CASE WHEN json_valid(geo_source) THEN geo_source ELSE '{}' END), '$.bbox') AS VARCHAR)",
                "= '{\"type\":\"name\",\"properties\":{\"name\":\"EPSG:4326\"}}', TRUE)",
                "json_extract_string((CASE WHEN json_valid(geo_source) THEN geo_source ELSE '{}' END), '$.type') = 'point' OR",
                "json_type(geo_coordinate) IN ('ARRAY', 'VARCHAR') OR coalesce(isinf(TRY_CAST(CAST(geo_coordinate AS VARCHAR) AS DOUBLE)), FALSE)",
                "json_extract_string((CASE WHEN json_valid(geo_source) THEN geo_source ELSE '{}' END), '$.type') = json_extract_string(ST_AsGeoJSON(",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "ST_GEOGFROMGEOJSON still reads past no bbox, crs or properties, as no recording shows it doing",
            query: "SELECT st_astext(st_geogfromgeojson(s)) AS t FROM input",
            expected_sql: &[
                "NOT list_has_any(json_keys((CASE WHEN json_valid(geo_source) THEN geo_source ELSE '{}' END)), ['bbox', 'crs', 'geometries', 'properties', 'geometry', 'features'])",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "TRY_TO_GEOMETRY gives NULL for text neither WKT nor GeoJSON reading takes, or whose parentheses do not balance, as a GEOMETRY(ANY)",
            query: "SELECT try_to_geometry(s) AS g FROM input",
            expected_sql: &[
                "OR ((length(geo_source) - length(replace(geo_source, '(', '')) <> length(geo_source) - length(replace(geo_source, ')', ''))) \
                 AND (geo_source = '' OR NOT regexp_matches(geo_source, '^[\\s{]')))) THEN CAST(NULL AS GEOMETRY)",
            ],
            expected_types: &[DatabricksType::Geometry(None)],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        for expected in test_case.expected_sql {
            assert!(
                converted.sql.contains(expected),
                "{}: {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<DatabricksType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_a_geometry_no_rule_handles_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "ST_SRID of a GEOMETRY(ANY) no TO_GEOMETRY in reach read, which keeps an SRID on each value",
            query: "SELECT st_srid(x) AS r FROM (SELECT to_geometry(s) AS x FROM input)",
            expected_reason: "ST_SRID of (GEOMETRY(ANY))",
        },
        RefuseTestCase {
            description: "a cast to GEOMETRY(ANY)",
            query: "SELECT CAST(g AS GEOMETRY(ANY)) AS r FROM input",
            expected_reason: "GEOMETRY(ANY)",
        },
        RefuseTestCase {
            description: "ordering by a GEOMETRY",
            query: "SELECT ordinal FROM input ORDER BY g",
            expected_reason: "no rule compares, orders, groups or deduplicates GEOMETRY",
        },
        RefuseTestCase {
            description: "grouping by a GEOGRAPHY",
            query: "SELECT count(*) AS n FROM input GROUP BY h",
            expected_reason: "no rule compares, orders, groups or deduplicates GEOMETRY",
        },
        RefuseTestCase {
            description: "SELECT DISTINCT of a GEOGRAPHY",
            query: "SELECT DISTINCT h FROM input",
            expected_reason: "no rule compares, orders, groups or deduplicates GEOMETRY",
        },
        RefuseTestCase {
            description: "a UNION of GEOGRAPHY values, which removes duplicates",
            query: "SELECT h FROM input UNION SELECT h FROM input",
            expected_reason: "",
        },
        RefuseTestCase {
            description: "MAX of a GEOGRAPHY",
            query: "SELECT max(h) AS m FROM input",
            expected_reason: "no rule converts MAX of GEOGRAPHY(4326)",
        },
        RefuseTestCase {
            description: "a window partitioned by a GEOGRAPHY",
            query: "SELECT row_number() OVER (PARTITION BY h ORDER BY ordinal) AS n FROM input",
            expected_reason: "GEOGRAPHY",
        },
        RefuseTestCase {
            description: "comparing two GEOMETRY values",
            query: "SELECT g = g AS e FROM input",
            expected_reason: "",
        },
        RefuseTestCase {
            description: "ST_ASBINARY with an explicit byte order",
            query: "SELECT st_asbinary(g, 'XDR') AS w FROM input",
            expected_reason: "outside its rewrite",
        },
    ];
    for test_case in test_cases {
        let reason = analyze(&format!("{FIXTURE}{}", test_case.query))
            .expect_err(test_case.description)
            .reason;
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
}

//! Databricks conversion of closed text readers into a result for each input text.

use sqlbabel_blocks::blocks::main::text_to_float::text_to_float;
use sqlbabel_blocks::blocks::main::text_to_number::text_to_number;
use sqlbabel_blocks::blocks::models::{NumberText, TextFailure};
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial::main::{
    decode_shape::decode_shape, members::members, valid_member::valid_member,
};
use sqlbabel_blocks::spatial_relations::main::relation::relation;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::{MetricTestCase, ReasonTestCase};

#[test]
fn given_closed_text_when_converting_strict_readers_then_map_each_text_to_its_result() {
    let number = |failure| {
        let target = SnowflakeType::Number {
            precision: 3,
            scale: 0,
        };
        let parse = text_to_number(
            "\"v\"",
            NumberText::Typed(target, failure),
            &ProvenanceLog::default(),
        )
        .expect("NUMBER(3,0) is a valid target");
        let parse = identify_raises(&parse).0;
        format!(
            "WITH t AS (SELECT ' 1.5' AS v UNION ALL SELECT '-2.5' UNION ALL SELECT 'e4' \
             UNION ALL SELECT '-.' UNION ALL SELECT '+e5' UNION ALL SELECT '1234' UNION ALL SELECT 'abc') SELECT {parse} AS r FROM t"
        )
    };
    let float = |failure| {
        let parse = identify_raises(&text_to_float(
            "\"v\"",
            (failure, false),
            &ProvenanceLog::default(),
        ))
        .0;
        format!(
            "WITH t AS (SELECT '0.1' AS v UNION ALL SELECT '-0' UNION ALL SELECT 'INF' \
             UNION ALL SELECT '-nan' UNION ALL SELECT 'x') SELECT {parse} AS r FROM t"
        )
    };
    let literal = {
        let target = SnowflakeType::Number {
            precision: 3,
            scale: 0,
        };
        let parse = text_to_number(
            "'1.5e1'",
            NumberText::Typed(target, TextFailure::Text),
            &ProvenanceLog::default(),
        )
        .expect("NUMBER(3,0) is a valid target");
        format!("SELECT {} AS r", identify_raises(&parse).0)
    };
    let (strict, strict_float) = (number(TextFailure::Text), float(TextFailure::Text));
    let test_cases = [
        MetricTestCase {
            description: "a half rounds away from zero after trimming whitespace",
            setup: None,
            query: strict.clone(),
            expected_sql: Some("WHEN `v` = ' 1.5' THEN CAST('2' AS DECIMAL(3,0))"),
        },
        MetricTestCase {
            description: "a negative half rounds away from zero",
            setup: None,
            query: strict.clone(),
            expected_sql: Some("WHEN `v` = '-2.5' THEN CAST('-3' AS DECIMAL(3,0))"),
        },
        MetricTestCase {
            description: "an exponent without a mantissa reads as zero",
            setup: None,
            query: strict.clone(),
            expected_sql: Some("WHEN `v` = 'e4' THEN CAST('0' AS DECIMAL(3,0))"),
        },
        MetricTestCase {
            description: "a signed point without digits reads as zero",
            setup: None,
            query: strict.clone(),
            expected_sql: Some("WHEN `v` = '-.' THEN CAST('0' AS DECIMAL(3,0))"),
        },
        MetricTestCase {
            description: "a signed exponent without a mantissa reads as zero",
            setup: None,
            query: strict.clone(),
            expected_sql: Some("WHEN `v` = '+e5' THEN CAST('0' AS DECIMAL(3,0))"),
        },
        MetricTestCase {
            description: "a strict reader raises its own overflow error",
            setup: None,
            query: strict.clone(),
            expected_sql: Some("WHEN `v` = '1234' THEN CAST(RAISE_ERROR('sqlbabel:100039#"),
        },
        MetricTestCase {
            description: "a strict reader raises its own unread-text error",
            setup: None,
            query: strict.clone(),
            expected_sql: Some("WHEN `v` = 'abc' THEN CAST(RAISE_ERROR('sqlbabel:100038#"),
        },
        MetricTestCase {
            description: "a double keeps its shortest spelling",
            setup: None,
            query: strict_float.clone(),
            expected_sql: Some("WHEN `v` = '0.1' THEN CAST('0.1' AS DOUBLE)"),
        },
        MetricTestCase {
            description: "a negative zero double keeps its sign",
            setup: None,
            query: strict_float.clone(),
            expected_sql: Some("WHEN `v` = '-0' THEN CAST('-0.0' AS DOUBLE)"),
        },
        MetricTestCase {
            description: "infinity keeps its special value",
            setup: None,
            query: strict_float.clone(),
            expected_sql: Some("WHEN `v` = 'INF' THEN CAST('Infinity' AS DOUBLE)"),
        },
        MetricTestCase {
            description: "a signed NaN reads as NaN",
            setup: None,
            query: strict_float.clone(),
            expected_sql: Some("WHEN `v` = '-nan' THEN CAST('NaN' AS DOUBLE)"),
        },
        MetricTestCase {
            description: "a strict float reader raises for unread text",
            setup: None,
            query: strict_float.clone(),
            expected_sql: Some("WHEN `v` = 'x' THEN CAST(RAISE_ERROR('sqlbabel:100038#"),
        },
        MetricTestCase {
            description: "a tolerant float reader yields null for unread text",
            setup: None,
            query: float(TextFailure::Null),
            expected_sql: Some("WHEN `v` = 'x' THEN CAST(NULL AS DOUBLE)"),
        },
        MetricTestCase {
            description: "an exponent shifts the exact digits before they round",
            setup: None,
            query: strict.replace("'abc'", "'5E-1'"),
            expected_sql: Some("WHEN `v` = '5E-1' THEN CAST('1' AS DECIMAL(3,0))"),
        },
        MetricTestCase {
            description: "a mantissa wider than the type overflows though its exponent shrinks it",
            setup: None,
            query: strict.replace("'abc'", "'1234e-2'"),
            expected_sql: Some("WHEN `v` = '1234e-2' THEN CAST(RAISE_ERROR('sqlbabel:100039#"),
        },
        MetricTestCase {
            description: "a mantissa longer than DuckDB reads exactly stays unconverted",
            setup: None,
            query: strict.replace("'abc'", &format!("'0.{}1e40'", "0".repeat(38))),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a literal text reads as its one result",
            setup: None,
            query: literal,
            expected_sql: Some("SELECT CAST('15' AS DECIMAL(3,0)) AS"),
        },
        MetricTestCase {
            description: "hexadecimal text, which the reader raises for, stays unconverted",
            setup: None,
            query: float(TextFailure::Null).replace("'x'", "' -0X1f'"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|c| c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_literal_wkt_or_wkb_when_converting_constructors_then_read_back_each_literal_only() {
    let read = |input: &str, name: &str, srid: &str, geographic: bool| {
        identify_raises(&decode_shape((input, srid, ""), name, geographic, false)).0
    };
    let decoded = |name: &str, srid: &str, geographic: bool, allow_invalid: bool| {
        identify_raises(&decode_shape(
            ("upper(\"v\")", srid, ""),
            name,
            geographic,
            allow_invalid,
        ))
        .0
    };
    let geometry = decoded("ST_GEOMFROMWKT", "coalesce(g[2],0)", false, false);
    let geography = decoded("ST_GEOGFROMWKT", "4326", true, false);
    let hex_geometry = read("upper(\"v\")", "ST_GEOMFROMWKB", "coalesce(g[2],0)", false);
    let hex_geography = read("upper(\"v\")", "ST_GEOGFROMWKB", "4326", true);
    let binary_geometry = read("hex(\"v\")", "ST_GEOMFROMWKB", "coalesce(g[2],0)", false);
    let detected = r#"list_transform(["v"], lambda raw: IF(regexp_matches(raw, '^\s*[\{\[]'), raw, upper(raw)))[1]"#;
    let try_geography = read(detected, "TRY_TO_GEOGRAPHY", "4326", true);
    let to_geography = read(detected, "TO_GEOGRAPHY", "4326", true);
    let formats = "SELECT 'point(10 20)' AS v UNION ALL \
                   SELECT '0101000020E610000000000000000024400000000000003440' UNION ALL \
                   SELECT '{\"type\":\"Point\",\"coordinates\":[10,20]}' UNION ALL \
                   SELECT 'not a shape' UNION ALL SELECT 'SRID=3857;POINT(10 20)'";
    let point = "010100000000000000000024400000000000003440";
    let foreign = "0101000020110F000000000000000024400000000000003440";
    let fraction = "0101000000000000000000F83F0000000000000040";
    let binary = |hex: &str| {
        format!(
            "SELECT unhex(list_transform(['{hex}'], lambda src: CASE WHEN src IS NOT NULL THEN \
             coalesce(CASE WHEN regexp_full_match(src, '(?:[0-9A-Fa-f]{{2}})*') THEN upper(src) \
             END, CAST(CAST(CAST('sqlbabel:100115#ae627d12dc6f: The following string is not a \
             legal hex-encoded value' AS INTEGER) AS \"NULL\") AS VARCHAR)) END)[1]) AS v"
        )
    };
    let texts = "SELECT 'POINT(10 20)' AS v UNION ALL SELECT 'SRID=3857;LINESTRING(0 0,1 2)' \
                 UNION ALL SELECT 'POINT(10)'";
    let wkt = |shape: &str, values: &str| {
        format!("WITH t AS ({values}) SELECT ({shape})['wkt'] AS r FROM t")
    };
    let checked = format!(
        "list_bool_and(list_transform({}, lambda w: {}))",
        members(&format!(
            "({})['wkt']",
            decoded("ST_GEOMFROMWKT", "coalesce(g[2],0)", false, true)
        )),
        valid_member()
    );
    let validity = |read: &str| {
        format!(
            "WITH t AS (SELECT 'POLYGON((0 0,10 10,10 0,0 10,0 0))' AS v UNION ALL \
             SELECT 'POLYGON((0 0,10 0,10 10,0 10,0 0))' UNION ALL SELECT CAST(NULL AS VARCHAR)) \
             SELECT {read} AS r FROM t"
        )
    };
    let test_cases = [
        MetricTestCase {
            description: "hex text keeps its point and a truncated point fails to parse",
            setup: None,
            query: wkt(
                &hex_geometry,
                &format!("SELECT '{foreign}' AS v UNION ALL SELECT '0101000000'"),
            ),
            expected_sql: Some(
                "WHEN '0101000020110F000000000000000024400000000000003440' THEN 'POINT(10 20)' \
                 WHEN '0101000000' THEN CAST(RAISE_ERROR('sqlbabel:100254#",
            ),
        },
        MetricTestCase {
            description: "a geography in another reference system fails to parse",
            setup: None,
            query: wkt(&hex_geography, &format!("SELECT '{foreign}' AS v")),
            expected_sql: Some("THEN CAST(RAISE_ERROR('sqlbabel:100254#"),
        },
        MetricTestCase {
            description: "binary decoded from checked hex reads back through its hex",
            setup: None,
            query: wkt(&binary_geometry, &binary(point)),
            expected_sql: Some(
                "CASE HEX(`v`) WHEN '010100000000000000000024400000000000003440' \
                 THEN 'POINT(10 20)' END",
            ),
        },
        MetricTestCase {
            description: "extended text keeps its shape without the reference prefix",
            setup: None,
            query: wkt(&geometry, texts),
            expected_sql: Some(
                "WHEN 'SRID=3857;LINESTRING(0 0,1 2)' THEN 'LINESTRING(0 0,1 2)' \
                 WHEN 'POINT(10)' THEN CAST(RAISE_ERROR('sqlbabel:100255#",
            ),
        },
        MetricTestCase {
            description: "the reference comes from the extended text",
            setup: None,
            query: format!(
                "WITH t AS ({texts}) SELECT CAST(({geometry})['srid'] AS DECIMAL(38,0)) AS r FROM t"
            ),
            expected_sql: Some(
                "WHEN 'POINT(10 20)' THEN CAST(0 AS DECIMAL(38,0)) \
                 WHEN 'SRID=3857;LINESTRING(0 0,1 2)' THEN CAST(3857 AS DECIMAL(38,0))",
            ),
        },
        MetricTestCase {
            description: "a geography outside its reference system fails to parse",
            setup: None,
            query: wkt(&geography, "SELECT 'SRID=3857;POINT(10 20)' AS v"),
            expected_sql: Some("THEN CAST(RAISE_ERROR('sqlbabel:100255#"),
        },
        MetricTestCase {
            description: "a detected format reads each literal and a tolerant failure is null",
            setup: None,
            query: wkt(&try_geography, formats),
            expected_sql: Some(
                "CASE `v` WHEN 'point(10 20)' THEN 'POINT(10 20)' \
                 WHEN '0101000020E610000000000000000024400000000000003440' THEN 'POINT(10 20)' \
                 WHEN '{\"type\":\"Point\",\"coordinates\":[10,20]}' THEN 'POINT(10 20)' \
                 WHEN 'not a shape' THEN CAST(NULL AS STRING) \
                 WHEN 'SRID=3857;POINT(10 20)' THEN CAST(NULL AS STRING) END",
            ),
        },
        MetricTestCase {
            description: "a detected format still raises when the constructor is strict",
            setup: None,
            query: wkt(&to_geography, "SELECT 'not a shape' AS v"),
            expected_sql: Some("WHEN 'not a shape' THEN CAST(RAISE_ERROR('sqlbabel:"),
        },
        MetricTestCase {
            description: "a crossing ring is invalid and a rectangle is valid",
            setup: None,
            query: validity(&checked),
            expected_sql: Some(
                "WHEN 'POLYGON((0 0,10 10,10 0,0 10,0 0))' THEN FALSE \
                 WHEN 'POLYGON((0 0,10 0,10 10,0 10,0 0))' THEN TRUE",
            ),
        },
        MetricTestCase {
            description: "a null test of validity is true only for a missing shape",
            setup: None,
            query: validity(&format!("({checked} IS NULL)")),
            expected_sql: Some("WHEN 'POLYGON((0 0,10 0,10 10,0 10,0 0))' THEN TRUE END IS NULL)"),
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|c| c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {result:?}",
            test_case.description
        );
    }
    let refusals = [
        ReasonTestCase {
            description: "a computed text is not a literal",
            query: wkt(&geometry, "SELECT 'POINT(1 2)' || '' AS v"),
            expected_reason: "spatial constructors translate only literal WKT or WKB inputs",
        },
        ReasonTestCase {
            description: "a fractional binary coordinate is not provably canonical",
            query: wkt(&hex_geometry, &format!("SELECT '{fraction}' AS v")),
            expected_reason: "spatial constructors translate only literal WKT or WKB inputs",
        },
        ReasonTestCase {
            description: "binary not decoded from a literal is refused",
            query: wkt(
                &binary_geometry,
                &format!("SELECT unhex('{point}' || '') AS v"),
            ),
            expected_reason: "spatial constructors translate only literal WKT or WKB inputs",
        },
        ReasonTestCase {
            description: "a fractional coordinate is not provably canonical",
            query: wkt(&geometry, "SELECT 'POINT(1.5 2)' AS v"),
            expected_reason: "spatial constructors translate only literal WKT or WKB inputs",
        },
    ];
    let line = wkt(
        &try_geography,
        "SELECT '{\"type\":\"LineString\",\"coordinates\":[[0,0],[1,1]]}' AS v",
    );
    assert!(
        analyze_databricks(&line).is_err(),
        "JSON other than a point is outside the detected formats"
    );
    for test_case in refusals {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result.as_ref().err().map(|r| r.reason.as_str()),
            Some(test_case.expected_reason),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_detected_rectangles_and_points_when_relating_them_then_read_back_each_pair() {
    let detected = |column: &str| {
        format!(
            r#"list_transform(["{column}"], lambda raw: IF(regexp_matches(raw, '^\s*[\{{\[]'), raw, upper(raw)))[1]"#
        )
    };
    let shape = |column: &str, srid: &str, compatible: &str, (name, geographic): (&str, bool)| {
        decode_shape(
            (&detected(column), srid, compatible),
            name,
            geographic,
            false,
        )
    };
    let planar = |name: &str| {
        identify_raises(&relation(
            name,
            &shape("v", "coalesce(g[2],0)", "", ("TO_GEOMETRY", false)),
            &shape("w", "coalesce(g[2],0)", "", ("TO_GEOMETRY", false)),
            false,
        ))
        .0
    };
    let rows = "SELECT 'POLYGON((0 0,10 0,10 10,0 10,0 0))' AS v, 'POINT(5 5)' AS w UNION ALL \
                SELECT 'POLYGON((0 0,10 0,10 10,0 10,0 0))', 'POINT(10 5)'";
    let read = |sql: &str| format!("WITH t AS ({rows}) SELECT {sql} AS r FROM t");
    let mismatch = identify_raises(&relation(
        "ST_COVERS",
        &shape("v", "coalesce(g[2],0)", "", ("TO_GEOMETRY", false)),
        &shape(
            "w",
            "3857",
            "coalesce(g[2],3857) = 3857 AND ",
            ("TO_GEOMETRY", false),
        ),
        false,
    ))
    .0;
    let sphere = identify_raises(&relation(
        "ST_CONTAINS",
        &shape("v", "4326", "", ("TO_GEOGRAPHY", true)),
        &shape("w", "4326", "", ("TO_GEOGRAPHY", true)),
        true,
    ))
    .0;
    let points =
        "SELECT 'POINT(0 0)' AS v, 'POINT(3 4)' AS w UNION ALL SELECT 'POINT(0 0)', 'POINT(-1 0)'";
    let measured = |sql: &str| format!("WITH t AS ({points}) SELECT {sql} AS r FROM t");
    let rounded = |sql: &str| {
        format!("(round(CAST({sql} AS DOUBLE) * CAST(1e6 AS DOUBLE)) / CAST(1e6 AS DOUBLE) + 0.0)")
    };
    let geographic = |name: &str| {
        identify_raises(&relation(
            name,
            &shape("v", "4326", "", ("TO_GEOGRAPHY", true)),
            &shape("w", "4326", "", ("TO_GEOGRAPHY", true)),
            true,
        ))
        .0
    };
    let within = |radius: u32| {
        format!(
            "list_transform([{}],lambda d: CASE WHEN d = 0 THEN TRUE WHEN abs(d - {radius}) < 1e-6 THEN {} ELSE d < {radius} END)[1]",
            geographic("ST_DISTANCE"),
            raised("Distance too close to the requested threshold")
        )
    };
    let meridian = "WITH t AS (SELECT 'POINT(0 0)' AS v, 'POINT(0 1)' AS w)";
    let test_cases = [
        MetricTestCase {
            description: "a planar distance between points is their exact hypotenuse",
            setup: None,
            query: measured(&planar("ST_DISTANCE")),
            expected_sql: Some("WHEN 'POINT(3 4)' THEN SQRT(POW(3, 2) + POW(4, 2))"),
        },
        MetricTestCase {
            description: "a rounded planar azimuth binds each pair's angle, turning westward ones",
            setup: None,
            query: measured(&rounded(&planar("ST_AZIMUTH"))),
            expected_sql: Some(
                "WHEN 'POINT(-1 0)' THEN ATAN2(-1, 0) + 2 * PI() WHEN 'POINT(3 4)' THEN ATAN2(3, 4) + 0 END END END), relation_value -> ",
            ),
        },
        MetricTestCase {
            description: "a degree of latitude is beyond 100 km",
            setup: None,
            query: format!("{meridian} SELECT {} AS r FROM t", within(100_000)),
            expected_sql: Some("WHEN 'POINT(0 1)' THEN FALSE"),
        },
        MetricTestCase {
            description: "a degree of latitude is within 120 km",
            setup: None,
            query: format!("{meridian} SELECT {} AS r FROM t", within(120_000)),
            expected_sql: Some("WHEN 'POINT(0 1)' THEN TRUE"),
        },
        MetricTestCase {
            description: "a degree of latitude, 111195.1 m, is beyond 111195 m",
            setup: None,
            query: format!("{meridian} SELECT {} AS r FROM t", within(111_195)),
            expected_sql: Some("WHEN 'POINT(0 1)' THEN FALSE"),
        },
        MetricTestCase {
            description: "a degree of latitude is within 111196 m",
            setup: None,
            query: format!("{meridian} SELECT {} AS r FROM t", within(111_196)),
            expected_sql: Some("WHEN 'POINT(0 1)' THEN TRUE"),
        },
        MetricTestCase {
            description: "a strict containment excludes a point on the rectangle's edge",
            setup: None,
            query: read(&planar("ST_CONTAINS")),
            expected_sql: Some("WHEN 'POINT(10 5)' THEN FALSE WHEN 'POINT(5 5)' THEN TRUE"),
        },
        MetricTestCase {
            description: "covering includes the edge",
            setup: None,
            query: read(&planar("ST_COVERS")),
            expected_sql: Some("WHEN 'POINT(10 5)' THEN TRUE WHEN 'POINT(5 5)' THEN TRUE"),
        },
        MetricTestCase {
            description: "a null test is true only for a missing operand",
            setup: None,
            query: read(&format!("({} IS NULL)", planar("ST_DISJOINT"))),
            expected_sql: Some("IS NULL THEN TRUE ELSE CASE `v` WHEN"),
        },
        MetricTestCase {
            description: "different references raise the reader's error",
            setup: None,
            query: read(&mismatch),
            expected_sql: Some("THEN CAST(RAISE_ERROR('sqlbabel:100388#"),
        },
        MetricTestCase {
            description: "a spherical containment reads the arc test",
            setup: None,
            query: read(&sphere),
            expected_sql: Some("WHEN 'POINT(10 5)' THEN FALSE WHEN 'POINT(5 5)' THEN TRUE"),
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|c| c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {result:?}",
            test_case.description
        );
    }
    let line = format!(
        "WITH t AS (SELECT 'LINESTRING(0 0,10 10)' AS v, 'POINT(5 5)' AS w) SELECT {} AS r FROM t",
        planar("ST_COVERS")
    );
    assert!(
        analyze_databricks(&line).is_err(),
        "a line has no bounding-box predicate"
    );
}

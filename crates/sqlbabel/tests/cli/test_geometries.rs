use crate::helpers::{
    convert_streams, converted_first_value, converted_run_error, databricks_column,
};
use crate::test_types::{ChainValueTestCase, RunErrorTestCase, ValueTestCase};

#[test]
fn given_h3_cells_when_reading_digits_then_respect_pentagon_and_resolution_boundaries() {
    let test_cases = [
        ChainValueTestCase {
            description: "a pentagon has no first nonzero digit one",
            sql: "SELECT H3_IS_VALID_CELL('81087ffffffffff')::VARCHAR AS r",
            expected_value: "false",
        },
        ChainValueTestCase {
            description: "a pentagon's six children include just one pentagon",
            sql: "SELECT ARRAY_SIZE(H3_CELL_TO_CHILDREN_STRING('8009FFFFFFFFFFF',2))::VARCHAR AS r",
            expected_value: "41",
        },
        ChainValueTestCase {
            description: "the deleted direction has the right parent bits but is not a child",
            sql: "SELECT ARRAY_CONTAINS('81087ffffffffff'::VARIANT,H3_CELL_TO_CHILDREN_STRING('8009fffffffffff',1))::VARCHAR AS r",
            expected_value: "false",
        },
        ChainValueTestCase {
            description: "parent output uses lowercase and fills unused digits",
            sql: "SELECT H3_CELL_TO_PARENT('89283082803FFFF',7) AS r",
            expected_value: "872830828ffffff",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_ambiguous_h3_inputs_when_validating_then_never_truncate_or_wrap() {
    let test_cases = [
        RunErrorTestCase {
            description: "a readable prefix does not prove a canonical cell",
            sql: "SELECT H3_IS_VALID_CELL('89283082803ffffZ') AS r",
            expected_mention: "canonical H3",
        },
        RunErrorTestCase {
            description: "a leading zero is outside the recorded spelling domain",
            sql: "SELECT H3_STRING_TO_INT('089283082803ffff') AS r",
            expected_mention: "canonical H3",
        },
        RunErrorTestCase {
            description: "a number beyond BIGINT raises instead of returning false",
            sql: "SELECT H3_IS_VALID_CELL(9223372036854775808) AS r",
            expected_mention: "100046",
        },
        RunErrorTestCase {
            description: "a finer cell cannot be an ancestor",
            sql: "SELECT H3_CELL_TO_PARENT('8009fffffffffff',1) AS r",
            expected_mention: "100415",
        },
    ];
    for test_case in test_cases {
        let error = converted_run_error(test_case.sql);
        assert!(
            error
                .as_deref()
                .is_some_and(|e| e.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_geography_when_testing_nulls_then_collection_keeps_the_other_point() {
    let test_cases = [
        ChainValueTestCase {
            description: "a collection keeps a point when the second argument is null",
            sql: "SELECT (ST_COLLECT(TO_GEOGRAPHY('POINT(3 5)'),TO_GEOGRAPHY(NULL::VARCHAR)) IS NULL)::VARCHAR AS r",
            expected_value: "false",
        },
        ChainValueTestCase {
            description: "a line needs both points",
            sql: "SELECT (ST_MAKELINE(TO_GEOGRAPHY('POINT(3 5)'),TO_GEOGRAPHY(NULL::VARCHAR)) IS NULL)::VARCHAR AS r",
            expected_value: "true",
        },
        ChainValueTestCase {
            description: "a point has dimension zero rather than null",
            sql: "SELECT (ST_DIMENSION(TO_GEOGRAPHY('POINT(3 5)')) IS NULL)::VARCHAR AS r",
            expected_value: "false",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_geography_when_reading_a_line_vertex_then_keep_its_reference_and_axis_order() {
    let test_cases = [
        ChainValueTestCase {
            description: "a negative index counts backwards from the final vertex",
            sql: "SELECT ST_ASEWKT(ST_POINTN(ST_GEOGFROMTEXT('LINESTRING(5 6,-7 12,9 0)'), -2)) AS r",
            expected_value: "SRID=4326;POINT(-7 12)",
        },
        ChainValueTestCase {
            description: "the line keeps its planar reference instead of adopting the geographic one",
            sql: "SELECT ST_ASEWKT(ST_ENDPOINT(TO_GEOMETRY('LINESTRING(5 6,-7 12,9 0)', 3857))) AS r",
            expected_value: "SRID=3857;POINT(9 0)",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_geography_when_measuring_then_follow_great_circle_edges() {
    let test_cases = [
        ChainValueTestCase {
            description: "degrees cannot stand in for metres",
            sql: "SELECT ROUND(ST_LENGTH(TO_GEOGRAPHY('LINESTRING(0 0,1 0)')),6)::VARCHAR AS r",
            expected_value: "111195.101177",
        },
        ChainValueTestCase {
            description: "an arc can reach north of both endpoints",
            sql: "SELECT ROUND(ST_YMAX(TO_GEOGRAPHY('LINESTRING(0 60,90 60)')),3)::VARCHAR AS r",
            expected_value: "67.792",
        },
        ChainValueTestCase {
            description: "the northern arc encloses a point outside the planar box",
            sql: "SELECT ST_CONTAINS(TO_GEOGRAPHY('POLYGON((-45 0,45 0,45 60,-45 60,-45 0))'),ST_MAKEPOINT(0,65))::VARCHAR AS r",
            expected_value: "true",
        },
        ChainValueTestCase {
            description: "the southern arc also bends north",
            sql: "SELECT ST_DISJOINT(TO_GEOGRAPHY('POLYGON((-45 60,45 60,45 75,-45 75,-45 60))'),ST_MAKEPOINT(0,65))::VARCHAR AS r",
            expected_value: "true",
        },
        ChainValueTestCase {
            description: "one square degree on the equator uses square metres",
            sql: "SELECT ROUND(ST_AREA(TO_GEOGRAPHY('POLYGON((0 0,1 0,1 1,0 1,0 0))')),2)::VARCHAR AS r",
            expected_value: "12364036567.08",
        },
        ChainValueTestCase {
            description: "the north edge switches arcs halfway through the overlap",
            sql: "SELECT ROUND(ST_AREA(ST_INTERSECTION(TO_GEOGRAPHY('POLYGON((-45 0,45 0,45 60,-45 60,-45 0))'),TO_GEOGRAPHY('POLYGON((-70 0,20 0,20 60,-70 60,-70 0))'))))::BIGINT::VARCHAR AS r",
            expected_value: "41561842728722",
        },
        ChainValueTestCase {
            description: "a diagonal segment has two round caps and a strip twice the radius wide",
            sql: "SELECT ROUND(ST_AREA(ST_BUFFER(TO_GEOMETRY('LINESTRING(1 2,4 6)'),2)),2)::VARCHAR AS r",
            expected_value: "32.49",
        },
        ChainValueTestCase {
            description: "a NULL hash gives a non-NULL planar point but a NULL geography",
            sql: "SELECT (ST_GEOMPOINTFROMGEOHASH(NULL::VARCHAR) IS NOT NULL AND ST_GEOGPOINTFROMGEOHASH(NULL::VARCHAR) IS NULL)::VARCHAR AS r",
            expected_value: "true",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_geography_when_a_reader_needs_planar_edges_then_refuse_even_through_a_vertex() {
    let test_cases = [
        ValueTestCase {
            description: "assigning 4326 to a planar point does not turn it into a geography",
            sql: "SELECT ST_DISTANCE(TO_GEOMETRY('POINT(1 2)',4326), ST_MAKEPOINT(0,0)) AS r",
            expected_value: "SBL0002",
        },
        ValueTestCase {
            description: "an endpoint is still a geography",
            sql: "SELECT ST_DISTANCE(ST_ENDPOINT(TO_GEOGRAPHY('LINESTRING(1 2,3 4)')), ST_MAKEPOINT(0,0)) AS r",
            expected_value: "SBL0002",
        },
    ];
    for test_case in test_cases {
        let (output, error) = convert_streams(test_case.sql, &["--no-config"]);
        assert!(
            output.is_empty() && error.contains(test_case.expected_value),
            "{}: {error}",
            test_case.description
        );
    }
}

#[test]
fn given_ambiguous_geography_coordinates_when_rendering_then_raise_before_normalizing() {
    let test_cases = [
        RunErrorTestCase {
            description: "the planar reader rejects a missing separator before DuckDB normalizes it",
            sql: "SELECT ST_ASWKT(TO_GEOGRAPHY(TO_GEOMETRY('POINT(1-2)',4326))) AS r",
            expected_mention: "Error parsing geometry input",
        },
        RunErrorTestCase {
            description: "a sign cannot stand in for coordinate whitespace",
            sql: "SELECT ST_ASWKT(TRY_TO_GEOGRAPHY('POINT(1-2)')) AS r",
            expected_mention: "supported geography domain",
        },
        RunErrorTestCase {
            description: "an integer cast would lose the sign of longitude zero",
            sql: "SELECT ST_ASWKT(ST_MAKEPOINT('-0'::FLOAT,5)) AS r",
            expected_mention: "supported geography domain",
        },
        RunErrorTestCase {
            description: "latitude negative zero is guarded independently",
            sql: "SELECT ST_Y(ST_MAKEPOINT(5,'-0'::FLOAT)) AS r",
            expected_mention: "supported geography domain",
        },
    ];
    for test_case in test_cases {
        let error = converted_run_error(test_case.sql);
        assert!(
            error
                .as_deref()
                .is_some_and(|e| e.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_planar_rectangle_when_reading_its_boundary_then_only_covers_includes_the_edge() {
    let test_cases = [
        ChainValueTestCase {
            description: "the boundary is outside the interior",
            sql: "SELECT ST_CONTAINS(TO_GEOMETRY('POLYGON((9 1,9 -2,3 -2,3 1,9 1))'), ST_MAKEGEOMPOINT(3, 0))::VARCHAR AS r",
            expected_value: "false",
        },
        ChainValueTestCase {
            description: "the boundary is still covered",
            sql: "SELECT ST_COVERS(TO_GEOMETRY('POLYGON((9 1,9 -2,3 -2,3 1,9 1))'), ST_MAKEGEOMPOINT(3, 0))::VARCHAR AS r",
            expected_value: "true",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_unsupported_planar_inputs_when_measuring_then_raise_instead_of_approximating() {
    let test_cases = [
        RunErrorTestCase {
            description: "a minus sign cannot replace the separator between coordinates",
            sql: "SELECT ST_ASWKT(TO_GEOMETRY('POINT(1-2)',4326)) AS r",
            expected_mention: "Error parsing geometry input",
        },
        RunErrorTestCase {
            description: "the shape cannot supply a second SRID",
            sql: "SELECT ST_ASEWKT(TO_GEOMETRY('SRID=3857;SRID=4326;POINT(1 2)')) AS r",
            expected_mention: "Error parsing geometry input",
        },
        RunErrorTestCase {
            description: "a literal SRID cannot silently override a prefixed one",
            sql: "SELECT ST_SRID(ST_GEOMFROMEWKT(' SRID=4326;POINT(1 2)', 3857)) AS r",
            expected_mention: "supported planar geometry domain",
        },
        RunErrorTestCase {
            description: "signed zeros still represent the same vertex",
            sql: "SELECT ST_ASTEXT(ST_GEOMFROMWKT('LINESTRING(0 1,-0 1)')) AS r",
            expected_mention: "supported planar geometry domain",
        },
        RunErrorTestCase {
            description: "a line must contain two distinct points unless invalid shapes are allowed",
            sql: "SELECT ST_ASTEXT(ST_GEOMFROMWKT('LINESTRING(100 102,100 102)')) AS r",
            expected_mention: "supported planar geometry domain",
        },
        RunErrorTestCase {
            description: "the triangle's bounding box contains the point but the triangle does not",
            sql: "SELECT ST_INTERSECTS(TO_GEOMETRY('POLYGON((0 0,4 0,0 4,0 0))'), ST_MAKEGEOMPOINT(3,3)) AS r",
            expected_mention: "axis-aligned rectangle",
        },
        RunErrorTestCase {
            description: "a crossing ring has no supported area even with allow_invalid",
            sql: "SELECT ST_AREA(TO_GEOMETRY('POLYGON((0 0,0 4,4 0,4 4,0 0))', TRUE)) AS r",
            expected_mention: "supported planar geometry domain",
        },
        RunErrorTestCase {
            description: "GeoJSON keys retain their case",
            sql: r#"SELECT ST_X(TO_GEOMETRY('{"type":"Point","COORDINATES":[3,8]}')) AS r"#,
            expected_mention: "supported planar geometry domain",
        },
    ];
    for test_case in test_cases {
        let error = converted_run_error(test_case.sql);
        assert!(
            error
                .as_deref()
                .is_some_and(|e| e.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_planar_text_when_reading_then_keep_the_reference_and_allowed_vertices() {
    let test_cases = [
        ChainValueTestCase {
            description: "a separated negative coordinate survives conversion to geography",
            sql: "SELECT ST_ASWKT(TO_GEOGRAPHY(TO_GEOMETRY('POINT(1 -2)',4326))) AS r",
            expected_value: "POINT(1 -2)",
        },
        ChainValueTestCase {
            description: "leading whitespace does not hide the spatial reference",
            sql: "SELECT ST_ASEWKT(TO_GEOMETRY(' SRID=4326;POINT(1 2)')) AS r",
            expected_value: "SRID=4326;POINT(1 2)",
        },
        ChainValueTestCase {
            description: "allow_invalid preserves a collapsed line",
            sql: "SELECT ST_ASTEXT(ST_GEOMFROMWKT('LINESTRING(100 102,100 102)', TRUE)) AS r",
            expected_value: "LINESTRING(100 102,100 102)",
        },
        ChainValueTestCase {
            description: "distinct vertices can share an axis",
            sql: "SELECT ST_ASTEXT(ST_GEOMFROMWKT('LINESTRING(100 102,100 103)')) AS r",
            expected_value: "LINESTRING(100 102,100 103)",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_planar_quadrilaterals_when_testing_validity_then_only_crossings_are_invalid() {
    let test_cases = [
        ChainValueTestCase {
            description: "a concave ring has one reflex vertex without crossing itself",
            sql: "SELECT ST_ISVALID(ST_GEOMFROMWKT('POLYGON((0 0,0 2,1 1,4 0,0 0))', TRUE))::VARCHAR AS r",
            expected_value: "true",
        },
        ChainValueTestCase {
            description: "the closing edge crosses the second edge",
            sql: "SELECT ST_ISVALID(ST_GEOMFROMWKT('POLYGON((0 0,0 4,4 0,4 4,0 0))', 3857, TRUE))::VARCHAR AS r",
            expected_value: "false",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_ewkb_when_reading_the_srid_then_all_four_bytes_survive() {
    let test_cases = [
        ChainValueTestCase {
            description: "the little-endian reference uses all four bytes",
            sql: "SELECT ST_SRID(ST_GEOMFROMEWKB('010100002004030201000000000000F03F0000000000000040'))::VARCHAR AS r",
            expected_value: "16909060",
        },
        ChainValueTestCase {
            description: "without the flag the first coordinate does not supply an SRID",
            sql: "SELECT ST_SRID(ST_GEOMFROMEWKB('0101000000000000000000F03F0000000000000040'))::VARCHAR AS r",
            expected_value: "0",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_recorded_shapes_and_srids_when_running_then_duckdb_returns_what_databricks_returned() {
    let test_cases = [
        ChainValueTestCase {
            description: "ST_SETSRID of a column SRID keeps each row's SRID, and NULL for a NULL shape or SRID",
            sql: "SELECT st_srid(st_setsrid(st_geomfromtext(x1), x2)) AS r FROM VALUES \
                  ('POINT(1 2)', 4326), ('LINESTRING(0 0, 1 1)', 3857), ('POINT(1 2)', 0), \
                  (CAST(NULL AS STRING), 4326), ('POINT(1 2)', CAST(NULL AS INT)) AS t(x1, x2)",
            expected_value: "Int(4326), Int(3857), Int(0), Null, Null",
        },
        ChainValueTestCase {
            description: "ST_SETSRID keeps the shape, written back as WKT",
            sql: "SELECT st_astext(st_setsrid(st_geomfromtext(x1), x2)) AS r FROM VALUES \
                  ('POINT(1 2)', 4326), ('LINESTRING(0 0, 1 1)', 3857), ('POINT(1 2)', CAST(NULL AS INT)) AS t(x1, x2)",
            expected_value: r#"Text("POINT(1 2)"), Text("LINESTRING(0 0,1 1)"), Null"#,
        },
        ChainValueTestCase {
            description: "ST_GEOMFROMTEXT with a literal SRID types the shape with that SRID",
            sql: "SELECT st_srid(st_geomfromtext(x1, 4326)) AS r FROM VALUES ('POINT(1 2)'), ('LINESTRING(0 0,1 1)') AS t(x1)",
            expected_value: "Int(4326), Int(4326)",
        },
        ChainValueTestCase {
            description: "ST_GEOMFROMWKB with a literal SRID types the shape with that SRID, NULL for NULL bytes",
            sql: "SELECT st_srid(st_geomfromwkb(x1, 3857)) AS r FROM VALUES \
                  (X'0101000000000000000000F03F0000000000000040'), (CAST(NULL AS BINARY)) AS t(x1)",
            expected_value: "Int(3857), Null",
        },
        ChainValueTestCase {
            description: "ST_GEOMFROMTEXT reads WKT in any letter case and with runs of spaces, as Databricks does",
            sql: "SELECT st_astext(st_geomfromtext(x1)) AS r FROM VALUES ('point ( 1   2 )'), ('LineString(0 0,  1 1)') AS t(x1)",
            expected_value: r#"Text("POINT(1 2)"), Text("LINESTRING(0 0,1 1)")"#,
        },
        ChainValueTestCase {
            description: "a GEOGRAPHY result column is written as Databricks returns it, SRID=4326 and its WKT",
            sql: "SELECT st_geogfromtext(x1) AS r FROM VALUES ('POINT(1 2)'), ('LINESTRING(0 0,1 1)'), (CAST(NULL AS STRING)) AS t(x1)",
            expected_value: r#"Text("SRID=4326;POINT(1 2)"), Text("SRID=4326;LINESTRING(0 0,1 1)"), Null"#,
        },
        ChainValueTestCase {
            description: "TO_GEOGRAPHY reads WKT with or without the SRID=4326 prefix",
            sql: "SELECT to_geography(x1) AS r FROM VALUES ('POINT(1 2)'), ('SRID=4326;POINT(1 2)') AS t(x1)",
            expected_value: r#"Text("SRID=4326;POINT(1 2)"), Text("SRID=4326;POINT(1 2)")"#,
        },
        ChainValueTestCase {
            description: "ST_ASTEXT writes a coordinate as a decimal for exponents -4 to 5 and in scientific notation outside them, as Databricks was recorded writing it",
            sql: "SELECT st_astext(st_geomfromtext(x1)) AS r FROM VALUES ('POINT(1e-10 1.2345e-05)'), ('POINT(0.0001 0.0009999)'), \
                  ('POINT(-0.00099999 99999.99)'), ('POINT(100000.5 999999.5)'), ('POINT(1000000 1234567.5)'), \
                  ('POINT(9999999 -12345678.5)'), ('POINT(1.5e-07 100000000)') AS t(x1)",
            expected_value: r#"Text("POINT(1e-10 1.2345e-05)"), Text("POINT(0.0001 0.0009999)"), Text("POINT(-0.00099999 99999.99)"), Text("POINT(100000.5 999999.5)"), Text("POINT(1e+06 1.2345675e+06)"), Text("POINT(9.999999e+06 -1.23456785e+07)"), Text("POINT(1.5e-07 1e+08)")"#,
        },
        ChainValueTestCase {
            description: "ST_ASGEOJSON writes each coordinate as ST_ASTEXT does",
            sql: "SELECT st_asgeojson(st_geomfromtext(x1)) AS r FROM VALUES ('POINT(1e-05 123450)'), ('POINT(1000000 -0.001)') AS t(x1)",
            expected_value: r#"Text("{\"type\":\"Point\",\"coordinates\":[1e-05,123450]}"), Text("{\"type\":\"Point\",\"coordinates\":[1e+06,-0.001]}")"#,
        },
        ChainValueTestCase {
            description: "ST_GEOMFROMTEXT reads a MULTIPOINT without inner parentheses, a LINESTRING Z, empty collections and a MULTIPOINT holding an empty point, written back as Databricks writes them",
            sql: "SELECT concat_ws(' | ', st_astext(g), st_asgeojson(g), CAST(st_srid(g) AS STRING)) AS r FROM \
                  (SELECT st_geomfromtext(x1) AS g FROM VALUES ('MULTIPOINT(1 2, 3 4)'), ('LINESTRING Z (0 0 1,1 1 2)'), \
                  ('GEOMETRYCOLLECTION EMPTY'), ('MULTIPOINT EMPTY'), ('MULTIPOINT((1 2),EMPTY)') AS t(x1))",
            expected_value: r#"Text("MULTIPOINT((1 2),(3 4)) | {\"type\":\"MultiPoint\",\"coordinates\":[[1,2],[3,4]]} | 0"), Text("LINESTRING Z (0 0 1,1 1 2) | {\"type\":\"LineString\",\"coordinates\":[[0,0,1],[1,1,2]]} | 0"), Text("GEOMETRYCOLLECTION EMPTY | {\"type\":\"GeometryCollection\",\"geometries\":[]} | 0"), Text("MULTIPOINT EMPTY | {\"type\":\"MultiPoint\",\"coordinates\":[]} | 0"), Text("MULTIPOINT((1 2),EMPTY) | {\"type\":\"MultiPoint\",\"coordinates\":[[1,2],[]]} | 0")"#,
        },
        ChainValueTestCase {
            description: "ST_GEOMFROMGEOJSON reads past a bbox, the EPSG:4326 crs and empty properties, and reads a MultiPoint, a Point with three coordinates and coordinates in exponent form",
            sql: r#"SELECT st_astext(st_geomfromgeojson(x1)) AS r FROM VALUES ('{"type":"Point","coordinates":[1,2],"bbox":[1,2,1,2]}'), ('{"type":"Point","coordinates":[1,2],"crs":{"type":"name","properties":{"name":"EPSG:4326"}}}'), ('{"type":"Point","coordinates":[1,2],"properties":{}}'), ('{"type":"MultiPoint","coordinates":[[1,2],[3,4]]}'), ('{"type":"Point","coordinates":[1,2,3]}'), ('{"type":"Point","coordinates":[1e-7,1.5e7]}'), ('{"type":"Point","coordinates":[-2.5E-4,123456.5]}') AS t(x1)"#,
            expected_value: r#"Text("POINT(1 2)"), Text("POINT(1 2)"), Text("POINT(1 2)"), Text("MULTIPOINT((1 2),(3 4))"), Text("POINT Z (1 2 3)"), Text("POINT(1e-07 1.5e+07)"), Text("POINT(-0.00025 123456.5)")"#,
        },
        ChainValueTestCase {
            description: "ST_GEOMFROMWKB reads a big-endian 2D point as its own little-endian WKB",
            sql: "SELECT hex(st_asbinary(st_geomfromwkb(x1))) AS r FROM VALUES (X'00000000013FF00000000000004000000000000000') AS t(x1)",
            expected_value: r#"Text("0101000000000000000000F03F0000000000000040")"#,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            databricks_column(test_case.sql).as_deref(),
            Ok(test_case.expected_value),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_shape_or_srid_no_recording_shows_when_running_then_duckdb_raises() {
    let test_cases = [
        RunErrorTestCase {
            description: "ST_SETSRID of a column SRID no recording shows raises rather than guessing whether Databricks accepts it",
            sql: "SELECT st_srid(st_setsrid(st_geomfromtext(x1), x2)) AS r FROM VALUES ('POINT(1 2)', 1234) AS t(x1, x2)",
            expected_mention: "no recording shows how Databricks reads this shape",
        },
        RunErrorTestCase {
            description: "ST_SETSRID evaluates its shape before its SRID, so text that is no WKT raises even beside a NULL SRID",
            sql: "SELECT st_srid(st_setsrid(st_geomfromtext(x1), x2)) AS r FROM VALUES ('not wkt', CAST(NULL AS INT)) AS t(x1, x2)",
            expected_mention: "the text is no WKT shape",
        },
        RunErrorTestCase {
            description: "the GEOGRAPHY readers read only WKT written as its shape is, as no recording shows them reading another letter case",
            sql: "SELECT st_astext(st_geogfromtext(x1)) AS r FROM VALUES ('point(1 2)') AS t(x1)",
            expected_mention: "no recording shows how Databricks reads this shape",
        },
        RunErrorTestCase {
            description: "TO_GEOGRAPHY of an SRID=3857 prefix, which no recording shows, raises",
            sql: "SELECT st_astext(to_geography(x1)) AS r FROM VALUES ('SRID=3857;POINT(1 2)') AS t(x1)",
            expected_mention: "no recording shows how Databricks reads this shape",
        },
        RunErrorTestCase {
            description: "a GEOMETRY result column still raises, as no recording shows how Databricks returns one",
            sql: "SELECT st_geomfromtext(x1) AS r FROM VALUES ('POINT(1 2)') AS t(x1)",
            expected_mention: "no recording shows how Databricks returns a GEOMETRY or GEOGRAPHY value",
        },
        RunErrorTestCase {
            description: "big-endian EWKB of a point with SRID 4326, which DuckDB reads as the bare point, raises",
            sql: "SELECT st_astext(st_geomfromwkb(x1)) AS r FROM VALUES (X'0020000001000010E63FF00000000000004000000000000000') AS t(x1)",
            expected_mention: "no recording shows how Databricks reads this shape",
        },
        RunErrorTestCase {
            description: "ST_GEOMFROMGEOJSON of a bbox other than the shape's own bounds raises",
            sql: r#"SELECT st_astext(st_geomfromgeojson(x1)) AS r FROM VALUES ('{"type":"Point","coordinates":[1,2],"bbox":[0,0,5,5]}') AS t(x1)"#,
            expected_mention: "no recording shows how Databricks reads this shape",
        },
        RunErrorTestCase {
            description: "ST_GEOMFROMGEOJSON rejects a lower-case type name, as Databricks does",
            sql: r#"SELECT st_astext(st_geomfromgeojson(x1)) AS r FROM VALUES ('{"type":"point","coordinates":[1,2]}') AS t(x1)"#,
            expected_mention: "argument rejected: the text is no GeoJSON shape",
        },
        RunErrorTestCase {
            description: "ST_GEOMFROMGEOJSON rejects a Point whose coordinates are nested one level too deep",
            sql: r#"SELECT st_astext(st_geomfromgeojson(x1)) AS r FROM VALUES ('{"type":"Point","coordinates":[[1,2]]}') AS t(x1)"#,
            expected_mention: "argument rejected: the text is no GeoJSON shape",
        },
        RunErrorTestCase {
            description: "ST_GEOMFROMGEOJSON rejects a coordinate given as a string",
            sql: r#"SELECT st_astext(st_geomfromgeojson(x1)) AS r FROM VALUES ('{"type":"Point","coordinates":["1",2]}') AS t(x1)"#,
            expected_mention: "argument rejected: the text is no GeoJSON shape",
        },
        RunErrorTestCase {
            description: "ST_GEOMFROMGEOJSON rejects a coordinate past the DOUBLE range",
            sql: r#"SELECT st_astext(st_geomfromgeojson(x1)) AS r FROM VALUES ('{"type":"Point","coordinates":[1e400,2]}') AS t(x1)"#,
            expected_mention: "argument rejected: the text is no GeoJSON shape",
        },
        RunErrorTestCase {
            description: "ST_GEOGFROMGEOJSON of a MultiPoint, which only ST_GEOMFROMGEOJSON is recorded reading, raises",
            sql: r#"SELECT st_astext(st_geogfromgeojson(x1)) AS r FROM VALUES ('{"type":"MultiPoint","coordinates":[[1,2],[3,4]]}') AS t(x1)"#,
            expected_mention: "no recording shows how Databricks reads this shape",
        },
        RunErrorTestCase {
            description: "WKT with a tab between coordinates, a spacing no recording shows, raises",
            sql: "SELECT st_astext(st_geomfromtext(concat('POINT(1', char(9), '2)'))) AS r",
            expected_mention: "no recording shows how Databricks reads this shape",
        },
    ];
    for test_case in test_cases {
        let error = databricks_column(test_case.sql).err();
        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

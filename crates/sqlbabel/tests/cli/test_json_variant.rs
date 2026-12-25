use crate::helpers::{convert_streams, databricks_column};
use crate::test_types::{ChainValueTestCase, ConvertedSqlTestCase, RunErrorTestCase};

#[test]
fn given_databricks_json_text_no_variant_reads_when_running_then_duckdb_raises_as_databricks_does()
{
    let test_cases = [
        RunErrorTestCase {
            description: "PARSE_JSON raises a malformed-JSON error where Databricks rejects the record",
            sql: "SELECT parse_json(s) AS r FROM VALUES ('2016-07-30') AS t(s)",
            expected_mention: "Malformed JSON",
        },
        RunErrorTestCase {
            description: "text that starts with a JSON value and goes on raises, as Databricks reads only that value",
            sql: "SELECT try_parse_json(s) AS r FROM VALUES ('true]') AS t(s)",
            expected_mention: "json_fidelity",
        },
        RunErrorTestCase {
            description: "FROM_JSON raises for a TIMESTAMP field at hour 24, which Databricks reads as malformed",
            sql: "SELECT from_json(s, 't TIMESTAMP') AS r FROM VALUES ('{\"t\":\"2024-01-01 24:00:00\"}') AS t(s)",
            expected_mention: "FROM_JSON of a field holding JSON no recording shows",
        },
        RunErrorTestCase {
            description: "SCHEMA_OF_VARIANT raises for an array mixing booleans and numbers, whose widening no recording shows",
            sql: "SELECT schema_of_variant(parse_json(s)) AS r FROM VALUES ('[true, 1.5]') AS t(s)",
            expected_mention: "json_fidelity",
        },
        RunErrorTestCase {
            description: "a VARIANT path holding an object cast to STRING raises, as no recording shows the numbers Databricks writes in it",
            sql: r#"SELECT parse_json(s):n::STRING AS r FROM VALUES ('{"n":{"a":1.50}}') AS t(s)"#,
            expected_mention: "json_fidelity",
        },
        RunErrorTestCase {
            description: "TO_JSON raises for a DOUBLE field from 10^21 below 10^26, which JDK 17 writes with more than its shortest digits",
            sql: "SELECT to_json(named_struct('z', z)) AS r FROM VALUES (CAST('1e23' AS DOUBLE)) AS t(z)",
            expected_mention: "no rule writes a DOUBLE",
        },
        RunErrorTestCase {
            description: "SCHEMA_OF_VARIANT_AGG raises for two objects of different fields, whose merge no recording shows",
            sql: r#"WITH input AS (SELECT * FROM VALUES (1, CAST(parse_json('{"a":1}') AS VARIANT)), (2, CAST(parse_json('{"b":1}') AS VARIANT)) AS input(ordinal, x1)) SELECT schema_of_variant_agg(x1) AS r FROM input"#,
            expected_mention: "json_fidelity",
        },
        RunErrorTestCase {
            description: "a VARIANT input column read through a join keeps PARSE_JSON's guards, raising for an exponent DuckDB spells otherwise",
            sql: "WITH input AS (SELECT * FROM VALUES (1, CAST(parse_json('1e5') AS VARIANT)) AS input(ordinal, x1)) SELECT to_json(a.x1) AS r FROM input a JOIN input b ON a.ordinal = b.ordinal",
            expected_mention: "json_fidelity",
        },
        RunErrorTestCase {
            description: "TO_VARIANT_OBJECT raises for a whole DECIMAL, which no recording shows Databricks holding in a VARIANT",
            sql: "SELECT to_json(to_variant_object(named_struct('n', n))) AS r FROM VALUES (CAST(2.00 AS DECIMAL(5,2))) AS t(n)",
            expected_mention: "a whole DECIMAL in a VARIANT",
        },
        RunErrorTestCase {
            description: "FROM_JSON in FAILFAST mode raises Databricks's malformed-record error for a field its type cannot hold",
            sql: r#"SELECT from_json(s, 'a INT', map('mode', 'FAILFAST')) AS r FROM VALUES ('{"a":"x"}') AS t(s)"#,
            expected_mention: "Malformed JSON",
        },
        RunErrorTestCase {
            description: "FROM_JSON raises for a DATE field in year 0000",
            sql: "SELECT from_json(s, 'd DATE') AS r FROM VALUES ('{\"d\":\"0000-01-01\"}') AS t(s)",
            expected_mention: "FROM_JSON of a field holding JSON no recording shows",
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

#[test]
fn given_databricks_json_text_when_parsed_as_a_variant_and_run_then_duckdb_returns_what_databricks_returned()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "an object is written with its keys in byte order and its numbers as Databricks writes them",
            sql: r#"SELECT parse_json('{"b":1.50,"B":[-12.0,0.1],"a":null}') AS r"#,
            expected_value: r#"Text("{\"B\":[-12,0.1],\"a\":null,\"b\":1.5}")"#,
        },
        ChainValueTestCase {
            description: "TRY_PARSE_JSON is NULL for text that starts with no complete JSON value",
            sql: r#"SELECT try_parse_json(s) AS r FROM VALUES ('Spark SQL'), ('2016-07-30'), ('1x'), ('"a'), ('nul'), (''), ('7') AS t(s)"#,
            expected_value: r#"Null, Null, Null, Null, Null, Null, Text("7")"#,
        },
        ChainValueTestCase {
            description: "IS_VARIANT_NULL is true for JSON null and false for a NULL VARIANT",
            sql: "SELECT is_variant_null(v) AS r FROM VALUES (parse_json('null')), (CAST(NULL AS VARIANT)) AS t(v)",
            expected_value: "Boolean(true), Boolean(false)",
        },
        ChainValueTestCase {
            description: "VARIANT_GET into DECIMAL(5,2) rounds half away from zero, and TRY_VARIANT_GET is NULL where it overflows",
            sql: "SELECT try_variant_get(parse_json(s), '$', 'DECIMAL(5,2)') AS r FROM VALUES ('12.345'), ('-12.345'), ('1.5'), ('7'), ('999.995'), ('null') AS t(s)",
            expected_value: "Decimal(Decimal { width: 5, scale: 2, value: 1235 }), Decimal(Decimal { width: 5, scale: 2, value: -1235 }), Decimal(Decimal { width: 5, scale: 2, value: 150 }), Decimal(Decimal { width: 5, scale: 2, value: 700 }), Null, Null",
        },
        ChainValueTestCase {
            description: "VARIANT_GET into DOUBLE reads a whole number or plain decimal, NULL for JSON null",
            sql: "SELECT variant_get(parse_json(s), '$', 'DOUBLE') AS r FROM VALUES ('1.5'), ('-7'), ('12.25'), ('null') AS t(s)",
            expected_value: "Double(1.5), Double(-7.0), Double(12.25), Null",
        },
        ChainValueTestCase {
            description: "VARIANT_GET into BOOLEAN reads a boolean, NULL where the path finds nothing",
            sql: r#"SELECT variant_get(parse_json(s), '$.t', 'BOOLEAN') AS r FROM VALUES ('{"t":true}'), ('{"t":false}'), ('{}') AS t(s)"#,
            expected_value: "Boolean(true), Boolean(false), Null",
        },
        ChainValueTestCase {
            description: "VARIANT_GET into BIGINT reads a string of a whole number as that number",
            sql: r#"SELECT variant_get(parse_json(s), '$', 'BIGINT') AS r FROM VALUES ('"12"'), ('"-7"'), ('"007"') AS t(s)"#,
            expected_value: "BigInt(12), BigInt(-7), BigInt(7)",
        },
        ChainValueTestCase {
            description: "TRY_VARIANT_GET into DECIMAL is NULL for an object or an array",
            sql: r#"SELECT try_variant_get(parse_json(s), '$', 'DECIMAL(5,2)') AS r FROM VALUES ('{"a":1}'), ('[1]') AS t(s)"#,
            expected_value: "Null, Null",
        },
        ChainValueTestCase {
            description: "TRY_VARIANT_GET into ARRAY<INT> reads each element, NULL for one it cannot read or JSON null",
            sql: r#"SELECT try_variant_get(parse_json(s), '$.c', 'ARRAY<INT>') AS r FROM VALUES ('{"c":[10,"x",null]}'), ('{}') AS t(s)"#,
            expected_value: r#"Text("[\"10\",null,null]"), Null"#,
        },
        ChainValueTestCase {
            description: "VARIANT_GET into ARRAY<STRING> reads a whole number as its text",
            sql: r#"SELECT variant_get(parse_json('[10,"x",null]'), '$', 'ARRAY<STRING>') AS r"#,
            expected_value: r#"Text("[\"10\",\"x\",null]")"#,
        },
        ChainValueTestCase {
            description: "VARIANT_GET into STRING writes an object or an array as its JSON, keys in byte order, as TO_JSON writes a VARIANT",
            sql: r#"SELECT variant_get(parse_json(s), '$.z', 'STRING') AS r FROM VALUES (1, '{"z":{"b":[1,"x",null],"a":true}}'), (2, '{"z":[{"y":2,"x":1}]}') AS t(o, s) ORDER BY o"#,
            expected_value: r#"Text("{\"a\":true,\"b\":[1,\"x\",null]}"), Text("[{\"x\":1,\"y\":2}]")"#,
        },
        ChainValueTestCase {
            description: "TO_VARIANT_OBJECT of DATE and DOUBLE fields writes them in byte order as Databricks does: a NULL field as null, a DOUBLE in Java's text, NaN quoted",
            sql: "SELECT to_json(to_variant_object(named_struct('z', z, 'd', d))) AS r FROM VALUES (1, DATE'0001-01-01', CAST('-0.0' AS DOUBLE)), (2, CAST(NULL AS DATE), CAST('1e300' AS DOUBLE)), (3, DATE'9999-12-31', CAST('NaN' AS DOUBLE)) AS t(o, d, z) ORDER BY o",
            expected_value: r#"Text("{\"d\":\"0001-01-01\",\"z\":-0.0}"), Text("{\"d\":null,\"z\":1.0E300}"), Text("{\"d\":\"9999-12-31\",\"z\":\"NaN\"}")"#,
        },
        ChainValueTestCase {
            description: "TO_JSON writes a DOUBLE field of up to four digits from 10^26 in Java's text, as JDK 17 writes its shortest digits there",
            sql: "SELECT to_json(named_struct('z', z)) AS r FROM VALUES (1, CAST('1e26' AS DOUBLE)), (2, CAST('-1.234e300' AS DOUBLE)) AS t(o, z) ORDER BY o",
            expected_value: r#"Text("{\"z\":1.0E26}"), Text("{\"z\":-1.234E300}")"#,
        },
        ChainValueTestCase {
            description: "SCHEMA_OF_VARIANT of TO_VARIANT_OBJECT names each field's type in byte order, VOID for a NULL field, and the VARIANT cast to STRING is its JSON",
            sql: "SELECT schema_of_variant(to_variant_object(named_struct('z', z, 'd', d))) || ' ' || to_variant_object(named_struct('z', z))::STRING AS r FROM VALUES (1, DATE'2024-02-29', CAST('-2.5e-7' AS DOUBLE)), (2, CAST(NULL AS DATE), CAST('1.5' AS DOUBLE)) AS t(o, d, z) ORDER BY o",
            expected_value: r#"Text("OBJECT<d: DATE, z: DOUBLE> {\"z\":-2.5E-7}"), Text("OBJECT<d: VOID, z: DOUBLE> {\"z\":1.5}")"#,
        },
        ChainValueTestCase {
            description: "a VARIANT path cast to STRING writes a number as Databricks does: a decimal without trailing zeros, a zero without its sign, an exponent as Java writes the DOUBLE, a long whole number as written; a string as it is and a missing field as NULL",
            sql: r#"SELECT parse_json(s):n::STRING AS r FROM VALUES (1, '{"n":1.50}'), (2, '{"n":-0.0}'), (3, '{"n":1.5E3}'), (4, '{"n":99999999999999999999999999999999999999}'), (5, '{"n":"x"}'), (6, '{"m":1}'), (7, '{"n":12345678901234567890.5}') AS t(o, s) ORDER BY o"#,
            expected_value: r#"Text("1.5"), Text("0"), Text("1500.0"), Text("99999999999999999999999999999999999999"), Text("x"), Null, Text("12345678901234567890.5")"#,
        },
        ChainValueTestCase {
            description: "VARIANT_GET into STRING and CAST of a VARIANT path to STRING write a number from its text alike",
            sql: r#"SELECT variant_get(parse_json(s), '$.n', 'STRING') || ' ' || CAST(parse_json(s):n AS STRING) AS r FROM VALUES (1, '{"n":1.0}'), (2, '{"n":100}'), (3, '{"n":1e2}'), (4, '{"n":0.10}') AS t(o, s) ORDER BY o"#,
            expected_value: r#"Text("1 1"), Text("100 100"), Text("100.0 100.0"), Text("0.1 0.1")"#,
        },
        ChainValueTestCase {
            description: "text with an exponent casts to the DOUBLE it rounds to, as Databricks reads it",
            sql: "SELECT s AS r FROM VALUES (1, CAST('-2.5e-7' AS DOUBLE)), (2, CAST('1E300' AS DOUBLE)), (3, CAST('0e5' AS DOUBLE)) AS t(o, s) ORDER BY o",
            expected_value: "Double(-2.5e-7), Double(1e300), Double(0.0)",
        },
        ChainValueTestCase {
            description: "SCHEMA_OF_VARIANT names a number from its text as Databricks does: a decimal by its digits without trailing zeros, a whole number past BIGINT as a DECIMAL, an exponent as a DOUBLE, a quoted number as a STRING",
            sql: r#"SELECT schema_of_variant(parse_json(s)) AS r FROM VALUES (1, '1.50'), (2, '0.001'), (3, '-0.0'), (4, '9223372036854775808'), (5, '1e2'), (6, '"1.50"') AS t(o, s) ORDER BY o"#,
            expected_value: r#"Text("DECIMAL(2,1)"), Text("DECIMAL(3,3)"), Text("DECIMAL(1,0)"), Text("DECIMAL(19,0)"), Text("DOUBLE"), Text("STRING")"#,
        },
        ChainValueTestCase {
            description: "SCHEMA_OF_VARIANT widens an array's numbers as Databricks does, a BIGINT to twenty whole digits beside a DECIMAL, the elements of an array of arrays together, strings beside numbers to VARIANT",
            sql: r#"SELECT schema_of_variant(parse_json(s)) AS r FROM VALUES (1, '[1, 2.5]'), (2, '[null, 1.25, 10.5]'), (3, '[[1],[2.5]]'), (4, '[1, "x", 2.5]'), (5, '{"b":[1,2.25],"a":"7"}') AS t(o, s) ORDER BY o"#,
            expected_value: r#"Text("ARRAY<DECIMAL(21,1)>"), Text("ARRAY<DECIMAL(4,2)>"), Text("ARRAY<ARRAY<DECIMAL(21,1)>>"), Text("ARRAY<VARIANT>"), Text("OBJECT<a: STRING, b: ARRAY<DECIMAL(22,2)>>")"#,
        },
        ChainValueTestCase {
            description: "SCHEMA_OF_VARIANT of a VARIANT input column names each number from the text PARSE_JSON read, an empty object OBJECT<> and an empty array ARRAY<VOID>",
            sql: r#"WITH input AS (SELECT * FROM VALUES (1, CAST(parse_json('1.50') AS VARIANT)), (2, CAST(parse_json('12345678901234567890') AS VARIANT)), (3, CAST(parse_json('1e5') AS VARIANT)), (4, CAST(NULL AS VARIANT)), (5, CAST(parse_json('{"a":[1,"x"],"b":{},"c":[1,2.5]}') AS VARIANT)), (6, CAST(parse_json('[]') AS VARIANT)) AS input(ordinal, x1)) SELECT schema_of_variant(x1) AS r FROM input ORDER BY ordinal"#,
            expected_value: r#"Text("DECIMAL(2,1)"), Text("DECIMAL(20,0)"), Text("DOUBLE"), Null, Text("OBJECT<a: ARRAY<VARIANT>, b: OBJECT<>, c: ARRAY<DECIMAL(21,1)>>"), Text("ARRAY<VOID>")"#,
        },
        ChainValueTestCase {
            description: "colon paths on a VARIANT input column: a bracketed key, a nested index, a string cast to INT, a decimal cast to STRING from its text, and NULL for a missing key, another shape or NULL",
            sql: r#"WITH input AS (SELECT * FROM VALUES (1, CAST(parse_json('{"k k":1,"a":{"b":[true,"2"]},"n":1.50}') AS VARIANT)), (2, CAST(parse_json('[1]') AS VARIANT)), (3, CAST(NULL AS VARIANT)) AS input(ordinal, x1)) SELECT concat_ws('|', CAST(x1:['k k'] AS STRING), CAST(x1:a.b[1]::INT AS STRING), x1:n::STRING, CAST(x1:a.b[0] AS STRING), coalesce(CAST(x1:none AS STRING), '-')) AS r FROM input ORDER BY ordinal"#,
            expected_value: r#"Text("1|2|1.5|true|-"), Text("-"), Text("-")"#,
        },
        ChainValueTestCase {
            description: "FROM_JSON reads nested ARRAY, MAP and STRUCT fields; a key in another case is absent, a failed INT field is NULL beside the fields that read, a top-level array is a struct of NULLs and empty text NULL",
            sql: r#"SELECT concat_ws('|', CASE WHEN q.r IS NULL THEN 'null' ELSE 'row' END, coalesce(CAST(q.r.a AS STRING), '-'), coalesce(CAST(q.r.b[0] AS STRING), '-'), coalesce(CAST(q.r.c['k'] AS STRING), '-'), coalesce(q.r.d.e, '-')) AS v FROM (SELECT o, from_json(s, 'a INT, b ARRAY<INT>, c MAP<STRING, INT>, d STRUCT<e: STRING>') AS r FROM VALUES (1, '{"a":1,"b":[1,null,3],"c":{"k":2},"d":{"e":"x"}}'), (2, '{"A":2,"b":[4]}'), (3, '{"a":1.5,"c":{"k":5}}'), (4, '{"a":"2","d":{"e":"y"}}'), (5, '[1]'), (6, '') AS t(o, s)) AS q ORDER BY o"#,
            expected_value: r#"Text("row|1|1|2|x"), Text("row|-|4|-|-"), Text("row|-|-|5|-"), Text("row|-|-|-|y"), Text("row|-|-|-|-"), Text("null|-|-|-|-")"#,
        },
        ChainValueTestCase {
            description: "SCHEMA_OF_VARIANT_AGG merges an object, an array and a string to VARIANT, and only NULL and JSON null to VOID",
            sql: r#"WITH input AS (SELECT * FROM VALUES (1, 1, CAST(parse_json('{"a":1}') AS VARIANT)), (2, 1, CAST(parse_json('[1,2]') AS VARIANT)), (3, 1, CAST(parse_json('"s"') AS VARIANT)), (4, 2, CAST(NULL AS VARIANT)), (5, 2, CAST(parse_json('null') AS VARIANT)), (6, 3, CAST(parse_json('[1,2]') AS VARIANT)), (7, 3, CAST(parse_json('[3]') AS VARIANT)) AS input(ordinal, g, x1)) SELECT schema_of_variant_agg(x1) AS r FROM input GROUP BY g ORDER BY g"#,
            expected_value: r#"Text("VARIANT"), Text("VOID"), Text("ARRAY<BIGINT>")"#,
        },
        ChainValueTestCase {
            description: "SCHEMA_OF_JSON_AGG keeps text that starts no JSON value as a corrupt record, and infers STRING from only NULL and empty text",
            sql: "SELECT schema_of_json_agg(s) AS r FROM VALUES (1, 'Spark SQL'), (1, '2016-07-30'), (1, ''), (2, ''), (2, CAST(NULL AS STRING)) AS t(g, s) GROUP BY g ORDER BY g",
            expected_value: r#"Text("STRUCT<_corrupt_record: STRING>"), Text("STRING")"#,
        },
        ChainValueTestCase {
            description: "a colon path on a VARIANT input column returns the VARIANT it finds, NULL for another shape or NULL",
            sql: r#"WITH input AS (SELECT * FROM VALUES (1, CAST(parse_json('{"k k":{"b":1},"a":2}') AS VARIANT)), (2, CAST(parse_json('[1]') AS VARIANT)), (3, CAST(NULL AS VARIANT)) AS input(ordinal, x1)) SELECT x1:['k k'] AS r FROM input ORDER BY ordinal"#,
            expected_value: r#"Text("{\"b\":1}"), Null, Null"#,
        },
        ChainValueTestCase {
            description: "TO_JSON and SCHEMA_OF_VARIANT of TO_VARIANT_OBJECT of a struct of an INT, a nested struct, an array, a DECIMAL and a DATE: keys in byte order at every depth, a NULL field as null and VOID, a DECIMAL without its trailing zeros",
            sql: "SELECT to_json(to_variant_object(named_struct('a', x1, 's', named_struct('d', x2), 'arr', array(x1, 2), 'n', x3, 'dt', x4))) || ' ' || schema_of_variant(to_variant_object(named_struct('n', x3, 'dt', x4))) AS r FROM VALUES (1, 1, 1.5D, CAST(1.50 AS DECIMAL(5,2)), DATE'2024-02-29'), (2, CAST(NULL AS INT), -0.0D, CAST(NULL AS DECIMAL(5,2)), CAST(NULL AS DATE)) AS t(o, x1, x2, x3, x4) ORDER BY o",
            expected_value: r#"Text("{\"a\":1,\"arr\":[1,2],\"dt\":\"2024-02-29\",\"n\":1.5,\"s\":{\"d\":1.5}} OBJECT<dt: DATE, n: DECIMAL(2,1)>"), Text("{\"a\":null,\"arr\":[null,2],\"dt\":null,\"n\":null,\"s\":{\"d\":-0.0}} OBJECT<dt: VOID, n: VOID>")"#,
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
fn given_databricks_variant_get_of_a_value_it_cannot_read_when_running_then_duckdb_raises() {
    let test_cases = [
        RunErrorTestCase {
            description: "VARIANT_GET into DECIMAL(5,2) of a number past its precision raises Databricks's invalid-cast error",
            sql: "SELECT variant_get(parse_json('123456.7'), '$', 'DECIMAL(5,2)') AS r",
            expected_mention: "the variant value cannot be cast to the type asked for",
        },
        RunErrorTestCase {
            description: "VARIANT_GET into ARRAY<INT> of an element it cannot read raises Databricks's invalid-cast error",
            sql: r#"SELECT variant_get(parse_json('[1,"x"]'), '$', 'ARRAY<INT>') AS r"#,
            expected_mention: "the variant value cannot be cast to the type asked for",
        },
        RunErrorTestCase {
            description: "VARIANT_GET into DECIMAL of an object raises Databricks's invalid-cast error",
            sql: r#"SELECT variant_get(parse_json('{"a":1}'), '$', 'DECIMAL(5,2)') AS r"#,
            expected_mention: "the variant value cannot be cast to the type asked for",
        },
        RunErrorTestCase {
            description: "VARIANT_GET into INT of a string of a whole number outside INT raises, as no recording shows Databricks casting it",
            sql: r#"SELECT variant_get(parse_json('"3000000000"'), '$', 'INT') AS r"#,
            expected_mention: "no recording shows Databricks casting to INT",
        },
        RunErrorTestCase {
            description: "VARIANT_GET into ARRAY<INT> of an object raises, as no recording shows Databricks casting it",
            sql: r#"SELECT variant_get(parse_json('{"a":1}'), '$', 'ARRAY<INT>') AS r"#,
            expected_mention: "no recording shows Databricks casting to ARRAY<INT>",
        },
        RunErrorTestCase {
            description: "VARIANT_GET into DOUBLE of a string raises, as no recording shows Databricks casting it",
            sql: "SELECT variant_get(parse_json('\"1.5\"'), '$', 'DOUBLE') AS r",
            expected_mention: "no recording shows Databricks casting to DOUBLE",
        },
        RunErrorTestCase {
            description: "VARIANT_GET into DOUBLE of an array raises, as no recording shows Databricks casting it",
            sql: "SELECT variant_get(parse_json('[1]'), '$', 'DOUBLE') AS r",
            expected_mention: "no recording shows Databricks casting to DOUBLE",
        },
        RunErrorTestCase {
            description: "VARIANT_GET into BOOLEAN of a number raises, as no recording shows Databricks casting it",
            sql: "SELECT variant_get(parse_json('1'), '$', 'BOOLEAN') AS r",
            expected_mention: "no recording shows Databricks casting to BOOLEAN",
        },
        RunErrorTestCase {
            description: "VARIANT_GET into DECIMAL of a string raises, as no recording shows Databricks casting it",
            sql: "SELECT variant_get(parse_json('\"1.5\"'), '$', 'DECIMAL(5,2)') AS r",
            expected_mention: "no recording shows Databricks casting to DECIMAL(5,2)",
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

#[test]
fn given_object_agg_over_a_window_when_converting_to_databricks_then_whole_numbers_collect_into_a_sorted_map()
 {
    let over = |value: &str| {
        format!(
            "WITH input AS (SELECT 'p' AS g, 'b' AS k, {value} AS v UNION ALL SELECT 'p', 'a', {value}) SELECT OBJECT_AGG(k, v::VARIANT) OVER (PARTITION BY g) AS r FROM input"
        )
    };
    let test_cases = [
        ConvertedSqlTestCase {
            description: "whole NUMBER values collect per partition into a map sorted by key",
            sql: "CAST(1 AS NUMBER(38,0))",
            expected_sql: "OVER (PARTITION BY `G`)), agg_entries -> CASE WHEN size(array_distinct(TRANSFORM(agg_entries, agg_entry -> agg_entry.key))) <> size(agg_entries) THEN CAST(RAISE_ERROR('sqlbabel:100103#",
        },
        ConvertedSqlTestCase {
            description: "fractional NUMBER values, whose text the reader trims with its own formula, are not collected",
            sql: "CAST(1.50 AS NUMBER(10,2))",
            expected_sql: "",
        },
    ];
    for test_case in test_cases {
        let (sql, errors) = convert_streams(
            &over(test_case.sql),
            &[
                "--dialect",
                "snowflake",
                "--target",
                "databricks",
                "--no-config",
            ],
        );
        let collected = sql.contains("to_json(map_from_entries(array_sort(agg_entries)))");
        assert_eq!(
            (collected, sql.contains(test_case.expected_sql)),
            (!test_case.expected_sql.is_empty(), true),
            "{}: {sql}{errors}",
            test_case.description
        );
    }
}

use crate::helpers::databricks_column;
use crate::test_types::{ChainValueTestCase, RunErrorTestCase};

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

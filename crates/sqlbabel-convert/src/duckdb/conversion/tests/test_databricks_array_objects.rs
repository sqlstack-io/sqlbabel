//! Databricks conversion of the objects the reader builds from pairs.

use sqlbabel_blocks::arrays::main::json_arrays_object::json_arrays_object;
use sqlbabel_blocks::variants::main::json_object_construct::json_object_construct;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::MetricTestCase;

#[test]
fn given_arrays_to_object_when_converting_then_databricks_pairs_variant_arrays_only_over_canonical_json()
 {
    let checked = |tag: &str, column: &str| {
        format!(
            r#"sqlbabel.json_checked_v7('#{tag}', CAST("INPUT"."{column}" AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])"#
        )
    };
    let raised = |message: &str| format!(r#"CAST(CAST('{message}' AS INTEGER) AS "NULL")"#);
    let query = |(keys, values): (&str, &str), (a, b): (&str, &str)| {
        let object = json_arrays_object(
            (keys, values),
            (
                &raised(
                    "sqlbabel:215001#8c83cf4222da: Key array and value array had unequal lengths in ARRAYS_TO_OBJECT",
                ),
                &raised(
                    "sqlbabel:215002#8c83d24222da: Key supplied for ARRAYS_TO_OBJECT does not have string type",
                ),
                &raised("Expected two arrays"),
            ),
        );
        format!(
            r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '{a}' AS "A", '{b}' AS "B") SELECT {object} AS "R" FROM "INPUT""#
        )
    };
    let checked_pair = (checked("836ea06f0630", "A"), checked("befa71e1bc69", "B"));
    let constructed = (
        "CAST(to_json([CAST(to_json('a') AS JSON), CAST(to_json(\"INPUT\".\"A\") AS JSON)]) AS JSON)",
        "CAST(to_json([CAST(json(CAST(CAST(1 AS DECIMAL(1,0)) AS VARCHAR)) AS JSON), CAST(to_json(\"INPUT\".\"B\") AS JSON)]) AS JSON)",
    );
    let test_cases = [
        MetricTestCase {
            description: "closed canonical JSON text is parsed as Databricks VARIANT arrays",
            setup: None,
            query: query(
                (&checked_pair.0, &checked_pair.1),
                (r#"["a","b"]"#, r#"[1,"x"]"#),
            ),
            expected_sql: Some("try_variant_get(parse_json(`A`), '$', 'ARRAY<VARIANT>')"),
        },
        MetricTestCase {
            description: "unequal lengths raise the reader's tagged error",
            setup: None,
            query: query((&checked_pair.0, &checked_pair.1), (r#"["a","b"]"#, "[1]")),
            expected_sql: Some("RAISE_ERROR('sqlbabel:215001#8c83cf4222da: Key array"),
        },
        MetricTestCase {
            description: "text Databricks would parse to other JSON than the reader checked is refused",
            setup: None,
            query: query(
                (&checked_pair.0, &checked_pair.1),
                (r#"["a", "b"]"#, r#"[1,"x"]"#),
            ),
            expected_sql: None,
        },
        MetricTestCase {
            description: "constructed text and whole numbers become VARIANT elements",
            setup: None,
            query: query(constructed, ("a", "b")),
            expected_sql: Some("array(CAST('a' AS VARIANT), CAST(`INPUT`.`A` AS VARIANT))"),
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

#[test]
fn given_constant_keys_with_kept_nulls_when_converting_then_databricks_writes_them_in_byte_order() {
    let object = |values: (&str, &str)| {
        let pairs = [
            ("'b'".to_owned(), values.0.to_owned()),
            ("'a'".to_owned(), values.1.to_owned()),
        ];
        let sql = json_object_construct(&pairs, (true, true), &ProvenanceLog::default());
        format!(
            r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", 'x' AS "K", CAST(1.5 AS DOUBLE) AS "D") SELECT {sql} AS "R" FROM "INPUT""#
        )
    };
    let test_cases = [
        MetricTestCase {
            description: "text and a whole number are VARIANT values under keys in byte order",
            setup: None,
            query: object((
                r#"to_json("INPUT"."K")"#,
                "json(CAST(CAST(1 AS DECIMAL(1,0)) AS VARCHAR))",
            )),
            expected_sql: Some("to_json(MAP('a', CAST(CAST("),
        },
        MetricTestCase {
            description: "a value of a type Databricks VARIANT holds differently is refused",
            setup: None,
            query: object((r#"to_json("INPUT"."D")"#, r#"to_json("INPUT"."K")"#)),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let actual = analyze_databricks(&test_case.query)
            .ok()
            .map(|result| result.sql);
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

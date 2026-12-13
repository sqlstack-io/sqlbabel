use crate::helpers::{convert_outcome, databricks_column, databricks_column_with, run_convert};
use crate::test_types::{
    ChainValueTestCase, ConvertTestCase, FlaggedColumnTestCase, RunErrorTestCase,
};

#[test]
fn given_databricks_arrays_of_structs_when_running_then_duckdb_returns_what_databricks_returned() {
    let test_cases = [
        ChainValueTestCase {
            description: "an array of structs as a result column is a JSON list of objects, each value as its text and NULL as null",
            sql: "SELECT array(named_struct('a', 1, 'b', 'x'), named_struct('a', NULL, 'b', NULL), NULL) AS r",
            expected_value: r#"Text("[{\"a\":\"1\",\"b\":\"x\"},{\"a\":null,\"b\":null},null]")"#,
        },
        ChainValueTestCase {
            description: "MAP_ENTRIES returns key and value structs in insertion order, NULL for a NULL map",
            sql: "SELECT map_entries(m) AS r FROM VALUES (1, map('b', 1, 'a', NULL)), (2, CAST(NULL AS MAP<STRING, INT>)) AS input(ordinal, m) ORDER BY ordinal",
            expected_value: r#"Text("[{\"key\":\"b\",\"value\":\"1\"},{\"key\":\"a\",\"value\":null}]"), Null"#,
        },
        ChainValueTestCase {
            description: "ARRAYS_ZIP names each field by its column and pads the shorter array with NULLs, NULL if any array is NULL",
            sql: "SELECT arrays_zip(x1, x2) AS r FROM VALUES (1, array(1, 2, 3), array('a', 'b')), (2, array(1), CAST(NULL AS ARRAY<STRING>)) AS input(ordinal, x1, x2) ORDER BY ordinal",
            expected_value: r#"Text("[{\"x1\":\"1\",\"x2\":\"a\"},{\"x1\":\"2\",\"x2\":\"b\"},{\"x1\":\"3\",\"x2\":null}]"), Null"#,
        },
        ChainValueTestCase {
            description: "INLINE returns a row per element and none for an empty or NULL array",
            sql: "SELECT b FROM (SELECT ordinal, inline(x1) FROM VALUES (1, CAST(array(named_struct('a', 1, 'b', 'x'), named_struct('a', 2, 'b', NULL)) AS ARRAY<STRUCT<a: INT, b: STRING>>)), (2, CAST(array() AS ARRAY<STRUCT<a: INT, b: STRING>>)), (3, CAST(NULL AS ARRAY<STRUCT<a: INT, b: STRING>>)) AS input(ordinal, x1)) ORDER BY ordinal, a",
            expected_value: "Text(\"x\"), Null",
        },
        ChainValueTestCase {
            description: "INLINE_OUTER keeps a row of NULLs for an empty and a NULL array",
            sql: "SELECT a FROM (SELECT ordinal, inline_outer(x1) FROM VALUES (1, CAST(array(named_struct('a', 1, 'b', 'x')) AS ARRAY<STRUCT<a: INT, b: STRING>>)), (2, CAST(array() AS ARRAY<STRUCT<a: INT, b: STRING>>)), (3, CAST(NULL AS ARRAY<STRUCT<a: INT, b: STRING>>)) AS input(ordinal, x1)) ORDER BY ordinal",
            expected_value: "Int(1), Null, Null",
        },
        ChainValueTestCase {
            description: "LATERAL VIEW INLINE names the fields by its aliases, in order",
            sql: "SELECT y FROM VALUES (1, array(named_struct('a', 2, 'b', 'p'), named_struct('a', 1, 'b', 'q'))) AS input(ordinal, x1) LATERAL VIEW inline(x1) t AS z, y ORDER BY z",
            expected_value: "Text(\"q\"), Text(\"p\")",
        },
        ChainValueTestCase {
            description: "INLINE of a NULL element returns a row of NULLs",
            sql: "SELECT a FROM (SELECT inline(array(named_struct('a', 1), NULL))) ORDER BY a NULLS LAST",
            expected_value: "Int(1), Null",
        },
        ChainValueTestCase {
            description: "an array of structs widens each field to its values' common type",
            sql: "SELECT a FROM (SELECT inline(array(named_struct('a', 1, 'b', NULL), named_struct('a', CAST(2 AS BIGINT), 'b', 'y')))) ORDER BY a",
            expected_value: "BigInt(1), BigInt(2)",
        },
        ChainValueTestCase {
            description: "a cast to another array of structs converts each element's fields by position",
            sql: "SELECT d FROM (SELECT inline(CAST(array(named_struct('a', 1, 'b', 'x')) AS ARRAY<STRUCT<c: BIGINT, d: STRING>>)))",
            expected_value: "Text(\"x\")",
        },
        ChainValueTestCase {
            description: "MAP_FROM_ENTRIES keeps the entries in order, writing each value as text, gives an empty map for an empty array and NULL for a NULL one",
            sql: "SELECT map_from_entries(x1) AS r FROM VALUES (1, CAST(array(named_struct('k', 'b', 'v', 2), named_struct('k', 'a', 'v', NULL)) AS ARRAY<STRUCT<k: STRING, v: INT>>)), (2, CAST(array() AS ARRAY<STRUCT<k: STRING, v: INT>>)), (3, CAST(NULL AS ARRAY<STRUCT<k: STRING, v: INT>>)) AS input(ordinal, x1) ORDER BY ordinal",
            expected_value: "Text(\"{\\\"b\\\":\\\"2\\\",\\\"a\\\":null}\"), Text(\"{}\"), Null",
        },
        ChainValueTestCase {
            description: "MAP_FROM_ENTRIES of an array holding a NULL entry is NULL",
            sql: "SELECT map_from_entries(array(named_struct('k', 'b', 'v', 2), NULL)) IS NULL AS r",
            expected_value: "Boolean(true)",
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
fn given_databricks_map_from_entries_of_a_null_or_repeated_key_when_running_then_duckdb_raises() {
    let test_cases = [
        RunErrorTestCase {
            description: "a key given twice raises",
            sql: "SELECT map_from_entries(array(named_struct('k', 'b', 'v', 2), named_struct('k', 'b', 'v', 3))) AS r",
            expected_mention: "a map key appears twice",
        },
        RunErrorTestCase {
            description: "a NULL key raises",
            sql: "SELECT map_from_entries(array(named_struct('k', CAST(NULL AS STRING), 'v', 2))) AS r",
            expected_mention: "a map key is NULL",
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
fn given_databricks_arrays_of_structs_outside_the_rules_when_converting_then_convert_refuses_them()
{
    let test_cases = [
        ConvertTestCase {
            description: "INLINE of an array of integers, which Databricks rejects",
            sql: "SELECT inline(x1) AS r FROM VALUES (1, array(1, 2)) AS input(ordinal, x1)",
            flags: &["--dialect", "databricks"],
            mention: "error[SBL0003]",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "MAP_FROM_ENTRIES of a string, which Databricks rejects",
            sql: "SELECT map_from_entries(x1) AS r FROM VALUES (1, 'x') AS input(ordinal, x1)",
            flags: &["--dialect", "databricks"],
            mention: "error[SBL0003]",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "an array of structs as a result column whose DECIMAL field no rule writes",
            sql: "SELECT array(named_struct('n', CAST(1 AS DECIMAL(5,2)))) AS r",
            flags: &["--dialect", "databricks"],
            mention: "no rule writes the ARRAY<STRUCT<n: DECIMAL(5,2)>> result column",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "ARRAYS_ZIP of an array that is no column, whose field Databricks names by its position",
            sql: "SELECT arrays_zip(array(1, 2)) AS r",
            flags: &["--dialect", "databricks"],
            mention: "no rule names the field ARRAYS_ZIP makes of an argument that is no column",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "ARRAYS_ZIP of a string, which Databricks rejects",
            sql: "SELECT arrays_zip(x1) AS r FROM VALUES ('x') AS input(x1)",
            flags: &["--dialect", "databricks"],
            mention: "error[SBL0003]",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "EXPLODE of an array of structs",
            sql: "SELECT explode(array(named_struct('a', 1))) AS s",
            flags: &["--dialect", "databricks"],
            mention: "no rule explodes a ARRAY<STRUCT<a: INT>>",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "TRANSFORM of an array of structs",
            sql: "SELECT size(transform(array(named_struct('a', 1)), e -> e.a)) AS r",
            flags: &["--dialect", "databricks"],
            mention: "no rule converts TRANSFORM of an array of structs",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "ordering by an array of structs",
            sql: "SELECT 1 AS r FROM VALUES (array(named_struct('a', 1))) AS input(x1) ORDER BY x1",
            flags: &["--dialect", "databricks"],
            mention: "no rule orders by an array",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "an array of structs with a struct field",
            sql: "SELECT size(CAST(NULL AS ARRAY<STRUCT<a: STRUCT<b: INT>>>)) AS r",
            flags: &["--dialect", "databricks"],
            mention: "no rule maps arrays of STRUCT elements with nested fields to DuckDB",
            expected_outcome: convert_outcome(1, false),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_approx_top_k_either_side_of_its_cutoff_or_over_no_rows_when_running_then_duckdb_returns_the_top_items_or_raises()
 {
    let test_cases = [
        FlaggedColumnTestCase {
            description: "12 distinct items, all a 16-slot sketch for maxItemsTracked 10 keeps exactly, return the top item",
            sql: "SELECT t.cnt FROM (SELECT approx_top_k(i, 1, 10) AS est FROM explode(sequence(1, 12)) AS s(i)) a LATERAL VIEW inline(a.est) t AS item, cnt",
            flags: &[],
            expected_value: Some("BigInt(1)"),
            expected_mention: "",
        },
        FlaggedColumnTestCase {
            description: "no rows return the empty ARRAY Spark builds from an empty sketch, not NULL",
            sql: "SELECT a.est IS NULL AS r FROM (SELECT approx_top_k(i, 1, 10) AS est FROM explode(sequence(1, 3)) AS s(i) WHERE i > 5) a",
            flags: &[],
            expected_value: Some("Boolean(false)"),
            expected_mention: "",
        },
        FlaggedColumnTestCase {
            description: "13 distinct items of count 1 each, more than the sketch keeps exactly, raise",
            sql: "SELECT t.cnt FROM (SELECT approx_top_k(i, 1, 10) AS est FROM explode(sequence(1, 13)) AS s(i)) a LATERAL VIEW inline(a.est) t AS item, cnt",
            flags: &[],
            expected_value: None,
            expected_mention: "top_k_cutoff",
        },
        FlaggedColumnTestCase {
            description: "13 distinct items whose top count 10 of 22 rows exceeds 7/16 of the rows return the top item",
            sql: "SELECT t.cnt FROM (SELECT approx_top_k(CASE WHEN i <= 10 THEN 0 ELSE i END, 1, 10) AS est FROM explode(sequence(1, 22)) AS s(i)) a LATERAL VIEW inline(a.est) t AS item, cnt",
            flags: &[],
            expected_value: Some("BigInt(10)"),
            expected_mention: "",
        },
        FlaggedColumnTestCase {
            description: "13 distinct items whose top count 9 of 21 rows is within 7/16 of the rows raise",
            sql: "SELECT t.cnt FROM (SELECT approx_top_k(CASE WHEN i <= 9 THEN 0 ELSE i END, 1, 10) AS est FROM explode(sequence(1, 21)) AS s(i)) a LATERAL VIEW inline(a.est) t AS item, cnt",
            flags: &[],
            expected_value: None,
            expected_mention: "top_k_cutoff",
        },
    ];
    for test_case in test_cases {
        let outcome = databricks_column_with(test_case.sql, test_case.flags);

        assert_eq!(
            outcome.as_deref().ok(),
            test_case.expected_value,
            "{}: {outcome:?}",
            test_case.description
        );
        assert!(
            outcome
                .as_ref()
                .err()
                .is_none_or(|error| error.contains(test_case.expected_mention)),
            "{}: {outcome:?}",
            test_case.description
        );
    }
}

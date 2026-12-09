//! Databricks arrays of structs and of arrays, built, inlined, flattened, read into maps and returned by MAP_ENTRIES, ARRAYS_ZIP and WINDOW, converted to DuckDB, and the ones refused.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::models::{DatabricksType, Element, StructField};
use crate::databricks::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_a_function_returning_an_array_of_structs_when_converted_then_it_is_written_as_databricks_writes_it()
 {
    let test_cases = [
        ConvertTestCase {
            description: "MAP_ENTRIES is an array of key and value structs, written as a JSON list of objects",
            query: "SELECT map_entries(map(s, x1)) AS r FROM input",
            expected_sql: &[
                "map_entries(",
                "ELSE '[' || array_to_string(list_transform(",
                "lambda element: coalesce(CASE WHEN coalesce(regexp_matches(struct_extract(element, 'key')",
                "ELSE '{' || '\"key\":' || coalesce(CAST(to_json(CAST(struct_extract(element, 'key') AS VARCHAR)) AS VARCHAR), 'null')",
                "END END, 'null')), ',') || ']' END AS \"r\"",
            ],
            expected_types: &[DatabricksType::Array(Element::Struct(&[
                StructField {
                    name: "key",
                    data_type: DatabricksType::String,
                },
                StructField {
                    name: "value",
                    data_type: DatabricksType::Int,
                },
            ]))],
        },
        ConvertTestCase {
            description: "ARRAYS_ZIP names each field after its column, pads with NULLs and is NULL when any array is",
            query: ", arrays AS (SELECT array(x1) AS a, array(s) AS b FROM input) \
                    SELECT arrays_zip(a, b) AS r FROM arrays",
            expected_sql: &[
                "(CASE WHEN \"a\" IS NULL OR \"b\" IS NULL THEN NULL ELSE list_transform(list_zip(\"a\", \"b\"), \
                 lambda element: {'a': element[1], 'b': element[2]}) END)",
            ],
            expected_types: &[DatabricksType::Array(Element::Struct(&[
                StructField {
                    name: "a",
                    data_type: DatabricksType::Int,
                },
                StructField {
                    name: "b",
                    data_type: DatabricksType::String,
                },
            ]))],
        },
        ConvertTestCase {
            description: "an array of structs widens a VOID field to the other elements' type",
            query: "SELECT array(named_struct('a', x1, 'b', s), named_struct('a', 2, 'b', NULL)) AS r FROM input",
            expected_sql: &["AS STRUCT(\"a\" INTEGER, \"b\" VARCHAR))]"],
            expected_types: &[DatabricksType::Array(Element::Struct(&[
                StructField {
                    name: "a",
                    data_type: DatabricksType::Int,
                },
                StructField {
                    name: "b",
                    data_type: DatabricksType::String,
                },
            ]))],
        },
        ConvertTestCase {
            description: "MAP_FROM_ENTRIES keys on the first field and is NULL for a NULL entry",
            query: "SELECT map_from_entries(array(named_struct('k', s, 'v', x1))) AS r FROM input",
            expected_sql: &[
                "list_position([{'k': \"s\", 'v': \"x1\"}], NULL) IS NOT NULL THEN NULL",
                "map(list_transform([{'k': \"s\", 'v': \"x1\"}], lambda element: struct_extract(element, 'k'))",
            ],
            expected_types: &[DatabricksType::Map(Element::String, Element::Int)],
        },
        ConvertTestCase {
            description: "FLATTEN of an array of arrays widening an empty one is NULL for a NULL inner array",
            query: "SELECT flatten(array(array(x1), array())) AS r FROM input",
            expected_sql: &[
                "list_position([[\"x1\"], CAST([] AS INTEGER[])], NULL) IS NOT NULL THEN NULL ELSE flatten(",
            ],
            expected_types: &[DatabricksType::Array(Element::Int)],
        },
        ConvertTestCase {
            description: "WINDOW counts ten-minute windows from the epoch and returns no row for a NULL time",
            query: "SELECT ordinal, window(CAST(s AS TIMESTAMP_NTZ), '10 Minutes') AS w FROM input",
            expected_sql: &[
                "% 600000000) + 600000000) % 600000000",
                "unnest(list_transform(list_filter([epoch_us((CASE WHEN \"s\" IS NULL",
                "strftime(",
            ],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::Struct(&[
                    StructField {
                        name: "start",
                        data_type: DatabricksType::TimestampNtz,
                    },
                    StructField {
                        name: "end",
                        data_type: DatabricksType::TimestampNtz,
                    },
                ]),
            ],
        },
        ConvertTestCase {
            description: "SESSION_WINDOW outside an aggregation is the time and the time plus the gap, no row for a NULL time",
            query: "SELECT ordinal, session_window(CAST(s AS TIMESTAMP_NTZ), '1 day 2 hours') AS w FROM input",
            expected_sql: &[
                "lambda element: element IS NOT NULL), lambda element: CAST({'start': make_timestamp(element), 'end': make_timestamp(element + 93600000000)}",
            ],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::Struct(&[
                    StructField {
                        name: "start",
                        data_type: DatabricksType::TimestampNtz,
                    },
                    StructField {
                        name: "end",
                        data_type: DatabricksType::TimestampNtz,
                    },
                ]),
            ],
        },
        ConvertTestCase {
            description: "SESSION_WINDOW of a zero gap keeps no row, as its session ends where it starts",
            query: "SELECT session_window(CAST(s AS TIMESTAMP_NTZ), '0 seconds') AS w FROM input",
            expected_sql: &["list_filter([epoch_us(", "lambda element: FALSE)"],
            expected_types: &[DatabricksType::Struct(&[
                StructField {
                    name: "start",
                    data_type: DatabricksType::TimestampNtz,
                },
                StructField {
                    name: "end",
                    data_type: DatabricksType::TimestampNtz,
                },
            ])],
        },
        ConvertTestCase {
            description: "INLINE returns a column per field, named after it, in parallel unnests",
            query: "SELECT ordinal, inline(array(named_struct('a', x1, 'b', s))) FROM input",
            expected_sql: &[
                "unnest(list_transform([{'a': \"x1\", 'b': \"s\"}], lambda element: struct_extract(element, 'a')))",
                "unnest(list_transform([{'a': \"x1\", 'b': \"s\"}], lambda element: struct_extract(element, 'b')))",
            ],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::Int,
                DatabricksType::String,
            ],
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
fn given_struct_array_elements_when_a_rule_would_compare_or_name_them_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "ARRAY_SORT of MAP_ENTRIES, whose struct elements no rule compares",
            query: "SELECT array_sort(map_entries(map(s, x1))) AS r FROM input",
            expected_reason: "no rule compares, sorts, dedups or writes FLOAT, DOUBLE, STRUCT or ARRAY array elements",
        },
        RefuseTestCase {
            description: "ARRAYS_ZIP of an expression, whose field Databricks names by its position",
            query: "SELECT arrays_zip(array(x1)) AS r FROM input",
            expected_reason: "no rule names an ARRAYS_ZIP field after an argument that is no bare column",
        },
        RefuseTestCase {
            description: "INLINE of an array of integers, which Databricks rejects",
            query: "SELECT inline(array(x1)) FROM input",
            expected_reason: "no rule inlines a ARRAY<INT>, no array of structs, which Databricks rejects",
        },
        RefuseTestCase {
            description: "ARRAY_CONTAINS of an array of arrays, whose elements no rule compares",
            query: "SELECT array_contains(array(array(x1)), array(x1)) AS r FROM input",
            expected_reason: "no rule compares, sorts, dedups or writes FLOAT, DOUBLE, STRUCT or ARRAY array elements",
        },
        RefuseTestCase {
            description: "an array of arrays as a result column, which no rule writes as Databricks does",
            query: "SELECT array(array(x1)) AS r FROM input",
            expected_reason: "ARRAY<ARRAY<INT>>",
        },
        RefuseTestCase {
            description: "MAP_FROM_ENTRIES of an array of integers, which Databricks rejects",
            query: "SELECT map_from_entries(array(x1)) AS r FROM input",
            expected_reason: "the arguments are outside its rewrite",
        },
        RefuseTestCase {
            description: "WINDOW whose duration is a column, which Databricks rejects",
            query: "SELECT window(CAST(s AS TIMESTAMP_NTZ), s) AS r FROM input",
            expected_reason: "no rule converts WINDOW whose duration is no constant string, which Databricks rejects",
        },
        RefuseTestCase {
            description: "WINDOW of a month, which counts no fixed microseconds",
            query: "SELECT window(CAST(s AS TIMESTAMP_NTZ), '1 month') AS r FROM input",
            expected_reason: "no rule converts the WINDOW duration '1 month'",
        },
        RefuseTestCase {
            description: "WINDOW below the millisecond, which no recording shows Databricks writing",
            query: "SELECT window(CAST(s AS TIMESTAMP_NTZ), '1500 microseconds') AS r FROM input",
            expected_reason: "no rule converts the WINDOW duration '1500 microseconds'",
        },
        RefuseTestCase {
            description: "WINDOW of a TIMESTAMP, whose struct text no recording shows",
            query: "SELECT window(CAST(s AS TIMESTAMP), '10 minutes') AS r FROM input",
            expected_reason: "no rule converts WINDOW of a TIMESTAMP",
        },
        RefuseTestCase {
            description: "WINDOW in a LATERAL VIEW, where Databricks reads no generator",
            query: "SELECT w FROM input LATERAL VIEW window(CAST(s AS TIMESTAMP_NTZ), '10 minutes') v AS w",
            expected_reason: "no rule converts the generator WINDOW",
        },
        RefuseTestCase {
            description: "SESSION_WINDOW as a grouping key, where Databricks merges overlapping sessions",
            query: "SELECT count(*) AS n FROM input GROUP BY session_window(CAST(s AS TIMESTAMP_NTZ), '10 minutes')",
            expected_reason: "SESSION_WINDOW",
        },
        RefuseTestCase {
            description: "SESSION_WINDOW in a SELECT list beside GROUP BY, where sessions merge",
            query: "SELECT session_window(CAST(s AS TIMESTAMP_NTZ), '10 minutes') AS w FROM input GROUP BY s",
            expected_reason: "no rule converts a SELECT list generator in a block with GROUP BY, HAVING or QUALIFY",
        },
        RefuseTestCase {
            description: "SESSION_WINDOW whose gap is a column, a dynamic gap",
            query: "SELECT session_window(CAST(s AS TIMESTAMP_NTZ), s) AS w FROM input",
            expected_reason: "only SESSION_WINDOW of a constant duration string converts",
        },
        RefuseTestCase {
            description: "SESSION_WINDOW of a month, which counts no fixed microseconds",
            query: "SELECT session_window(CAST(s AS TIMESTAMP_NTZ), '1 month') AS w FROM input",
            expected_reason: "no rule converts the SESSION_WINDOW duration '1 month'",
        },
        RefuseTestCase {
            description: "SESSION_WINDOW of a TIMESTAMP, whose struct text no recording shows",
            query: "SELECT session_window(CAST(s AS TIMESTAMP), '10 minutes') AS w FROM input",
            expected_reason: "no rule converts SESSION_WINDOW of a TIMESTAMP",
        },
        RefuseTestCase {
            description: "an array of structs whose field names differ has no one element type",
            query: "SELECT array(named_struct('a', x1), named_struct('b', x1)) AS r FROM input",
            expected_reason: "the arguments are outside its rewrite",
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

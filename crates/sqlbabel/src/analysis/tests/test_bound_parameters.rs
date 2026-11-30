use crate::analysis::tests::helpers::{bound_replay, own_layout};
use crate::analysis::tests::test_types::{BoundReplayTestCase, OwnLayoutTestCase};

/// A SQLite case binding a number, a name and a blob, the name numbered after ?1 as SQLite numbers it.
const BOUND_CASE: &str = r#"category = "translation"
construct = "sl.expressions.expr.parameters"
session_profile = "sqlite-default-v1"

[[case]]
id = "t001"
description = "d"
columns = [{ name = "x1", type = "integer" }]
rows = [["1"]]
query = "SELECT ?1 / 2 AS a, :t || 'x' AS b, ?3 AS c FROM input"
order = "bag"
binding = [{ marker = "?1", value = "7" }, { marker = ":t", value = "'ab'" }, { marker = "?3", value = "x'00ff'" }]
tags = ["type-combination"]
"#;

#[test]
fn given_a_sqlite_case_binding_parameters_when_converted_and_replayed_then_duckdb_computes_with_each_value_in_its_storage_class()
 {
    let test_cases = [BoundReplayTestCase {
        description: "an integer, a named text and a blob, each bound in its storage class",
        case_file: BOUND_CASE,
        expected_row: (3, "abx".to_owned(), vec![0x00, 0xff]),
        expected_source_types: Some(vec![
            "INTEGER".to_owned(),
            "TEXT".to_owned(),
            "BLOB".to_owned(),
        ]),
    }];

    for test_case in test_cases {
        let (row, source_types) = bound_replay(test_case.case_file);

        assert_eq!(row, test_case.expected_row, "{}", test_case.description);
        assert_eq!(
            source_types, test_case.expected_source_types,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_sql_the_formatter_refuses_when_verify_lays_it_out_then_only_a_bound_case_execution_counts_as_its_own_layout()
 {
    let test_cases = [
        OwnLayoutTestCase {
            description: "a bound case's one-line execution is its own layout",
            sql: "EXECUTE bound(CAST(7 AS BIGINT), 'x')",
            expected_own_layout: Some(true),
        },
        OwnLayoutTestCase {
            description: "a line the formatter refuses still fails",
            sql: "SELECT 1 +",
            expected_own_layout: None,
        },
        OwnLayoutTestCase {
            description: "an execution of another prepared statement still fails",
            sql: "EXECUTE other(CAST(7 AS BIGINT))",
            expected_own_layout: None,
        },
        OwnLayoutTestCase {
            description: "a bound execution over two lines still fails",
            sql: "EXECUTE bound(1,\n2)",
            expected_own_layout: None,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            own_layout(test_case.sql),
            test_case.expected_own_layout,
            "{}",
            test_case.description
        );
    }
}

//! Binding parameter markers: SQLite's numbering, each value's storage class, and the refusals.

use crate::sqlite::analysis::main::analyze::analyze_bound;
use crate::sqlite::conversion::models::StorageClass;
use crate::sqlite::conversion::tests::test_types::ParameterTestCase;

#[test]
fn given_bound_markers_when_converted_then_each_is_a_duckdb_parameter_typed_by_its_value_or_refused_naming_it()
 {
    let test_cases = [
        ParameterTestCase {
            description: "an integer computes as an integer, with no cast",
            sql: "SELECT ?1 / 2 AS r",
            bindings: &[("?1", "7")],
            expected_sql: "SELECT $1 // 2 AS \"r\"",
            expected_values: &["CAST(7 AS BIGINT)"],
            expected_classes: &[StorageClass::Integer],
            expected_refusal: "",
        },
        ParameterTestCase {
            description: "DuckDB numbers follow SQLite's numbers, not the order the markers appear in",
            sql: "SELECT ?3 AS a, ?1 AS b",
            bindings: &[("?3", "'x'"), ("?1", "-2.5")],
            expected_sql: "SELECT $2 AS \"a\", $1 AS \"b\"",
            expected_values: &["CAST(-2.5 AS DOUBLE)", "CAST('x' AS VARCHAR)"],
            expected_classes: &[StorageClass::Text, StorageClass::Real],
            expected_refusal: "",
        },
        ParameterTestCase {
            description: "a name takes the next number, so ?2 after :a is the same parameter, bound once",
            sql: "SELECT ?1 AS a, :b AS b, ?2 AS c",
            bindings: &[("?1", "1"), (":b", "x'01'")],
            expected_sql: "SELECT $1 AS \"a\", $2 AS \"b\", $2 AS \"c\"",
            expected_values: &["CAST(1 AS BIGINT)", "from_hex('01')"],
            expected_classes: &[
                StorageClass::Integer,
                StorageClass::Blob,
                StorageClass::Blob,
            ],
            expected_refusal: "",
        },
        ParameterTestCase {
            description: "the one ? takes the number after the names before it",
            sql: "SELECT @a AS a, ? AS b",
            bindings: &[("@a", "1"), ("?2", "2")],
            expected_sql: "SELECT $1 AS \"a\", $2 AS \"b\"",
            expected_values: &["CAST(1 AS BIGINT)", "CAST(2 AS BIGINT)"],
            expected_classes: &[StorageClass::Integer, StorageClass::Integer],
            expected_refusal: "",
        },
        ParameterTestCase {
            description: "a NULL value binds NULL",
            sql: "SELECT $a AS r",
            bindings: &[("$a", "NULL")],
            expected_sql: "SELECT CAST($1 AS BIGINT) AS \"r\"",
            expected_values: &["NULL"],
            expected_classes: &[StorageClass::Null],
            expected_refusal: "",
        },
        ParameterTestCase {
            description: "a marker bound to no value",
            sql: "SELECT :a AS r",
            bindings: &[],
            expected_sql: "",
            expected_values: &[],
            expected_classes: &[],
            expected_refusal: "the parameter :a is bound to no value",
        },
        ParameterTestCase {
            description: "a value for a marker the statement does not name",
            sql: "SELECT ?1 AS r",
            bindings: &[("?1", "1"), (":z", "2")],
            expected_sql: "",
            expected_values: &[],
            expected_classes: &[],
            expected_refusal: "a value is bound to :z",
        },
        ParameterTestCase {
            description: "one parameter bound by its name and its number",
            sql: "SELECT :a AS a, ?1 AS b",
            bindings: &[(":a", "1"), ("?1", "2")],
            expected_sql: "",
            expected_values: &[],
            expected_classes: &[],
            expected_refusal: "the parameter :a is bound to more than one value",
        },
        ParameterTestCase {
            description: "two ? markers, whose order the tree does not keep",
            sql: "SELECT ? AS a, ? AS b",
            bindings: &[("?1", "1"), ("?2", "2")],
            expected_sql: "",
            expected_values: &[],
            expected_classes: &[],
            expected_refusal: "more than one `?`",
        },
        ParameterTestCase {
            description: "a value that is no literal",
            sql: "SELECT ?1 AS r",
            bindings: &[("?1", "abs(-1)")],
            expected_sql: "",
            expected_values: &[],
            expected_classes: &[],
            expected_refusal: "the bound value abs(-1) is no single literal",
        },
    ];
    for test_case in test_cases {
        let bindings: Vec<(String, String)> = test_case
            .bindings
            .iter()
            .map(|(marker, value)| ((*marker).to_owned(), (*value).to_owned()))
            .collect();
        let description = test_case.description;
        match (
            analyze_bound(test_case.sql, &bindings),
            test_case.expected_refusal,
        ) {
            (Ok(converted), "") => {
                assert_eq!(converted.sql, test_case.expected_sql, "{description}");
                assert_eq!(
                    converted.parameters, test_case.expected_values,
                    "{description}"
                );
                let classes: Vec<StorageClass> =
                    converted.columns.iter().map(|(_, class)| *class).collect();
                assert_eq!(classes, test_case.expected_classes, "{description}");
            }
            (Err(refusal), expected) if !expected.is_empty() => assert!(
                refusal.reason.contains(expected),
                "{description}: {}",
                refusal.reason
            ),
            (Ok(converted), _) => panic!("{description}: converted to {}", converted.sql),
            (Err(refusal), _) => panic!("{description}: refused: {}", refusal.reason),
        }
    }
}

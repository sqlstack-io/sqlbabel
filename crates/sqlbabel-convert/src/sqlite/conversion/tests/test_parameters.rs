//! Binding parameter markers: SQLite's numbering, each value's storage class, and the refusals.

use crate::sqlite::conversion::models::StorageClass;
use crate::sqlite::conversion::tests::helpers::bound_conversion;
use crate::sqlite::conversion::tests::test_types::{BoundConversion, ParameterTestCase};

#[test]
fn given_bound_markers_when_converted_then_each_is_a_duckdb_parameter_typed_by_its_value_or_refused_naming_it()
 {
    let test_cases = [
        ParameterTestCase {
            description: "an integer computes as an integer, with no cast",
            sql: "SELECT ?1 / 2 AS r",
            bindings: &[("?1", "7")],
            expected_conversion: Ok(BoundConversion {
                sql: "SELECT $1 // 2 AS \"r\"",
                values: &["CAST(7 AS BIGINT)"],
                classes: &[StorageClass::Integer],
            }),
        },
        ParameterTestCase {
            description: "DuckDB numbers follow SQLite's numbers, not the order the markers appear in",
            sql: "SELECT ?3 AS a, ?1 AS b",
            bindings: &[("?3", "'x'"), ("?1", "-2.5")],
            expected_conversion: Ok(BoundConversion {
                sql: "SELECT $2 AS \"a\", $1 AS \"b\"",
                values: &["CAST(-2.5 AS DOUBLE)", "CAST('x' AS VARCHAR)"],
                classes: &[StorageClass::Text, StorageClass::Real],
            }),
        },
        ParameterTestCase {
            description: "a name takes the next number, so ?2 after :a is the same parameter, bound once",
            sql: "SELECT ?1 AS a, :b AS b, ?2 AS c",
            bindings: &[("?1", "1"), (":b", "x'01'")],
            expected_conversion: Ok(BoundConversion {
                sql: "SELECT $1 AS \"a\", $2 AS \"b\", $2 AS \"c\"",
                values: &["CAST(1 AS BIGINT)", "from_hex('01')"],
                classes: &[
                    StorageClass::Integer,
                    StorageClass::Blob,
                    StorageClass::Blob,
                ],
            }),
        },
        ParameterTestCase {
            description: "the one ? takes the number after the names before it",
            sql: "SELECT @a AS a, ? AS b",
            bindings: &[("@a", "1"), ("?2", "2")],
            expected_conversion: Ok(BoundConversion {
                sql: "SELECT $1 AS \"a\", $2 AS \"b\"",
                values: &["CAST(1 AS BIGINT)", "CAST(2 AS BIGINT)"],
                classes: &[StorageClass::Integer, StorageClass::Integer],
            }),
        },
        ParameterTestCase {
            description: "a NULL value binds NULL",
            sql: "SELECT $a AS r",
            bindings: &[("$a", "NULL")],
            expected_conversion: Ok(BoundConversion {
                sql: "SELECT CAST($1 AS BIGINT) AS \"r\"",
                values: &["NULL"],
                classes: &[StorageClass::Null],
            }),
        },
        ParameterTestCase {
            description: "a marker bound to no value",
            sql: "SELECT :a AS r",
            bindings: &[],
            expected_conversion: Err(
                "the parameter :a has no bound value; pass --bind :a=LITERAL (bindings= in Python)",
            ),
        },
        ParameterTestCase {
            description: "a value for a marker the statement does not name",
            sql: "SELECT ?1 AS r",
            bindings: &[("?1", "1"), (":z", "2")],
            expected_conversion: Err("a value is bound to :z, which the statement does not name"),
        },
        ParameterTestCase {
            description: "one parameter bound by its name and its number",
            sql: "SELECT :a AS a, ?1 AS b",
            bindings: &[(":a", "1"), ("?1", "2")],
            expected_conversion: Err("the parameter :a is bound to more than one value"),
        },
        ParameterTestCase {
            description: "two ? markers, whose order the tree does not keep",
            sql: "SELECT ? AS a, ? AS b",
            bindings: &[("?1", "1"), ("?2", "2")],
            expected_conversion: Err(
                "the statement has more than one `?`; number each parameter as ?N",
            ),
        },
        ParameterTestCase {
            description: "a value that is no literal",
            sql: "SELECT ?1 AS r",
            bindings: &[("?1", "abs(-1)")],
            expected_conversion: Err("the bound value abs(-1) is no single literal"),
        },
        ParameterTestCase {
            description: "a literal followed by another statement",
            sql: "SELECT ?1 AS r",
            bindings: &[("?1", "1; DROP TABLE t")],
            expected_conversion: Err("the bound value 1; DROP TABLE t is no single literal"),
        },
        ParameterTestCase {
            description: "a sign before an expression that folds to a constant",
            sql: "SELECT ?1 AS r",
            bindings: &[("?1", "-abs(-1)")],
            expected_conversion: Err("the bound value -abs(-1) is no single literal"),
        },
        ParameterTestCase {
            description: "a sign before a string",
            sql: "SELECT ?1 AS r",
            bindings: &[("?1", "-'1'")],
            expected_conversion: Err("the bound value -'1' is no single literal"),
        },
        ParameterTestCase {
            description: "a signed number is one literal",
            sql: "SELECT ?1 AS r",
            bindings: &[("?1", "+ 3")],
            expected_conversion: Ok(BoundConversion {
                sql: "SELECT $1 AS \"r\"",
                values: &["CAST(3 AS BIGINT)"],
                classes: &[StorageClass::Integer],
            }),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            bound_conversion(test_case.sql, test_case.bindings),
            test_case
                .expected_conversion
                .map(BoundConversion::owned)
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

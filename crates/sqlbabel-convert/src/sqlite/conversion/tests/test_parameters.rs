//! Binding parameter markers: SQLite's numbering, each value's storage class, and the refusals.

use crate::sqlite::analysis::main::analyze_bound::analyze_bound;
use crate::sqlite::analysis::main::analyze_effect::analyze_effect;
use crate::sqlite::analysis::main::analyze_inline::analyze_inline;
use crate::sqlite::conversion::models::StorageClass;
use crate::sqlite::conversion::tests::helpers::bound_conversion;
use crate::sqlite::conversion::tests::test_types::{
    BoundConversion, InlineDivergenceTestCase, ParameterTestCase, ScriptBindingTestCase,
};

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
            description: "for PREPARE, ?N binds a name SQLite numbers N, as sqlite3_bind does",
            sql: "SELECT :x AS r",
            bindings: &[("?1", "5")],
            expected_conversion: Ok(BoundConversion {
                sql: "SELECT $1 AS \"r\"",
                values: &["CAST(5 AS BIGINT)"],
                classes: &[StorageClass::Integer],
            }),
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

#[test]
fn given_a_script_with_bound_markers_when_converted_then_each_marker_is_its_literal_or_the_script_is_refused()
 {
    let test_cases = [
        ScriptBindingTestCase {
            description: "each statement takes the values its markers name, a name in every statement naming it",
            statements: &[
                "CREATE TABLE t(a INTEGER, b TEXT)",
                "INSERT INTO t VALUES (?1, :b)",
                "UPDATE t SET a = a + ?2 WHERE b = :b RETURNING a",
            ],
            bindings: &[("?1", "1"), (":b", "'x'"), ("?2", "5")],
            expected_statements: &[
                "CREATE TABLE \"t\" (\"a\" BIGINT, \"b\" VARCHAR)",
                "INSERT INTO \"t\" VALUES (CAST(1 AS BIGINT), CAST('x' AS VARCHAR))",
                "UPDATE \"t\" SET \"a\" = \"a\" + CAST(5 AS BIGINT) WHERE \"b\" = CAST('x' AS VARCHAR) RETURNING \"a\"",
            ],
            expected_refusal: "",
        },
        ScriptBindingTestCase {
            description: "?N binds no name another statement numbers N",
            statements: &[
                "CREATE TABLE t(a INTEGER)",
                "INSERT INTO t VALUES (:x)",
                "UPDATE t SET a = a + ?1 RETURNING a",
            ],
            bindings: &[("?1", "5")],
            expected_statements: &[],
            expected_refusal: "the parameter :x has no bound value; pass --bind :x=LITERAL (bindings= in Python)",
        },
        ScriptBindingTestCase {
            description: "a value no statement names",
            statements: &["CREATE TABLE t(a INTEGER)", "INSERT INTO t VALUES (?1)"],
            bindings: &[("?1", "1"), (":z", "2")],
            expected_statements: &[],
            expected_refusal: "a value is bound to :z, which no statement names",
        },
        ScriptBindingTestCase {
            description: "a view naming a parameter, which SQLite refuses",
            statements: &[
                "CREATE TABLE t(a INTEGER)",
                "CREATE VIEW v AS SELECT ?1 AS b",
            ],
            bindings: &[("?1", "1")],
            expected_statements: &[],
            expected_refusal: "parameters are not allowed in views",
        },
        ScriptBindingTestCase {
            description: "a view naming a parameter no value is bound to is refused as a view, not for the value",
            statements: &[
                "CREATE TABLE t(a INTEGER)",
                "CREATE VIEW v AS SELECT a FROM t WHERE a = :x",
            ],
            bindings: &[],
            expected_statements: &[],
            expected_refusal: "parameters are not allowed in views",
        },
    ];
    for test_case in test_cases {
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let bindings: Vec<(String, String)> = test_case
            .bindings
            .iter()
            .map(|(marker, value)| ((*marker).to_owned(), (*value).to_owned()))
            .collect();
        let converted = analyze_effect((&[], &statements), &[], &bindings);
        let converted_statements: Vec<String> = converted
            .as_ref()
            .map_or_else(|_| Vec::new(), |converted| converted.statements.clone());
        let reason: String = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        let expected_statements: Vec<String> = test_case
            .expected_statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        assert_eq!(
            (
                converted_statements,
                reason.contains(test_case.expected_refusal),
                reason.is_empty()
            ),
            (
                expected_statements,
                true,
                test_case.expected_refusal.is_empty()
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_an_integer_bound_in_place_when_converting_arithmetic_then_only_values_that_leave_64_bits_rely_on_the_overflow_divergence()
 {
    let test_cases = [
        InlineDivergenceTestCase {
            description: "a value written in place whose sum stays within 64 bits relies on nothing",
            sql: "SELECT ?1 + 1 AS r",
            bindings: &[("?1", "41")],
            inline: true,
            expected_divergences: &[],
        },
        InlineDivergenceTestCase {
            description: "the largest integer written in place computes in doubles as SQLite does, relying on nothing",
            sql: "SELECT ?1 + 1 AS r",
            bindings: &[("?1", "9223372036854775807")],
            inline: true,
            expected_divergences: &[],
        },
        InlineDivergenceTestCase {
            description: "a prepared parameter may be bound to any value, so its sum relies on the divergence",
            sql: "SELECT ?1 + 1 AS r",
            bindings: &[("?1", "41")],
            inline: false,
            expected_divergences: &[("integer_overflow_real", &["node:add"])],
        },
    ];
    for test_case in test_cases {
        let bindings: Vec<(String, String)> = test_case
            .bindings
            .iter()
            .map(|(marker, value)| ((*marker).to_owned(), (*value).to_owned()))
            .collect();
        let converted = match test_case.inline {
            true => analyze_inline(test_case.sql, &bindings),
            false => analyze_bound(test_case.sql, &bindings),
        }
        .unwrap_or_else(|refusal| panic!("{}: refused: {}", test_case.description, refusal.reason));
        let divergences: Vec<(&str, Vec<&str>)> = converted
            .provenance
            .divergences
            .iter()
            .map(|(name, constructs)| {
                (
                    name.as_str(),
                    constructs.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            divergences,
            test_case
                .expected_divergences
                .iter()
                .map(|(name, constructs)| (*name, constructs.to_vec()))
                .collect::<Vec<_>>(),
            "{}",
            test_case.description
        );
    }
}

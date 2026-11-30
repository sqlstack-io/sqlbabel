//! Binding parameter markers: SQLite's numbering, each value's storage class, and the refusals.

use crate::sqlite::analysis::main::analyze::analyze_bound;
use crate::sqlite::conversion::models::StorageClass;

fn owned(bindings: &[(&str, &str)]) -> Vec<(String, String)> {
    bindings
        .iter()
        .map(|(marker, value)| ((*marker).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn given_bound_markers_when_converted_then_each_is_a_duckdb_parameter_typed_by_its_value() {
    let test_cases: &[(&str, &str, &[(&str, &str)], &str, &[&str], &[StorageClass])] = &[
        (
            "an integer computes as an integer, with no cast",
            "SELECT ?1 / 2 AS r",
            &[("?1", "7")],
            "SELECT $1 // 2 AS \"r\"",
            &["CAST(7 AS BIGINT)"],
            &[StorageClass::Integer],
        ),
        (
            "DuckDB numbers follow SQLite's numbers, not the order the markers appear in",
            "SELECT ?3 AS a, ?1 AS b",
            &[("?3", "'x'"), ("?1", "-2.5")],
            "SELECT $2 AS \"a\", $1 AS \"b\"",
            &["CAST(-2.5 AS DOUBLE)", "CAST('x' AS VARCHAR)"],
            &[StorageClass::Text, StorageClass::Real],
        ),
        (
            "a name takes the next number, so ?2 after :a is the same parameter, bound once",
            "SELECT ?1 AS a, :b AS b, ?2 AS c",
            &[("?1", "1"), (":b", "x'01'")],
            "SELECT $1 AS \"a\", $2 AS \"b\", $2 AS \"c\"",
            &["CAST(1 AS BIGINT)", "from_hex('01')"],
            &[StorageClass::Integer, StorageClass::Blob, StorageClass::Blob],
        ),
        (
            "the one ? takes the number after the names before it",
            "SELECT @a AS a, ? AS b",
            &[("@a", "1"), ("?2", "2")],
            "SELECT $1 AS \"a\", $2 AS \"b\"",
            &["CAST(1 AS BIGINT)", "CAST(2 AS BIGINT)"],
            &[StorageClass::Integer, StorageClass::Integer],
        ),
        (
            "a NULL value binds NULL",
            "SELECT $a AS r",
            &[("$a", "NULL")],
            "SELECT CAST($1 AS BIGINT) AS \"r\"",
            &["NULL"],
            &[StorageClass::Null],
        ),
    ];
    for (description, sql, bindings, expected_sql, expected_values, expected_classes) in test_cases
    {
        let converted = analyze_bound(sql, &owned(bindings))
            .unwrap_or_else(|refusal| panic!("{description}: refused: {}", refusal.reason));
        assert_eq!(converted.sql, *expected_sql, "{description}");
        assert_eq!(converted.parameters, *expected_values, "{description}");
        let classes: Vec<StorageClass> = converted.columns.iter().map(|(_, class)| *class).collect();
        assert_eq!(classes, *expected_classes, "{description}");
    }
}

#[test]
fn given_markers_and_values_that_do_not_pair_when_converted_then_conversion_refuses_naming_the_marker()
 {
    let test_cases: &[(&str, &str, &[(&str, &str)], &str)] = &[
        (
            "a marker bound to no value",
            "SELECT :a AS r",
            &[],
            "the parameter :a is bound to no value",
        ),
        (
            "a value for a marker the statement does not name",
            "SELECT ?1 AS r",
            &[("?1", "1"), (":z", "2")],
            "a value is bound to :z",
        ),
        (
            "one parameter bound by its name and its number",
            "SELECT :a AS a, ?1 AS b",
            &[(":a", "1"), ("?1", "2")],
            "the parameter :a is bound to more than one value",
        ),
        (
            "two ? markers, whose order the tree does not keep",
            "SELECT ? AS a, ? AS b",
            &[("?1", "1"), ("?2", "2")],
            "more than one `?`",
        ),
        (
            "a value that is no literal",
            "SELECT ?1 AS r",
            &[("?1", "abs(-1)")],
            "the bound value abs(-1) is no single literal",
        ),
    ];
    for (description, sql, bindings, expected_reason) in test_cases {
        let refusal = match analyze_bound(sql, &owned(bindings)) {
            Ok(converted) => panic!("{description}: converted to {}", converted.sql),
            Err(refusal) => refusal,
        };
        assert!(
            refusal.reason.contains(expected_reason),
            "{description}: {}",
            refusal.reason
        );
    }
}

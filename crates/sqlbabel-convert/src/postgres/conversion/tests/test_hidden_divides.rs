//! A whole-number divide by zero beside a NULL, which PostgreSQL raises and DuckDB could miss.

use crate::postgres::analysis::main::analyze::analyze;
use crate::postgres::conversion::models::PostgresType;
use crate::postgres::conversion::tests::test_types::ConvertTestCase;

const FIXTURE: &str = "WITH t AS (SELECT * FROM (VALUES (CAST(1 AS bigint), CAST(7 AS bigint), CAST(2 AS bigint))) AS t(n, a, b)) ";

#[test]
fn given_a_divide_beside_a_value_when_converted_then_a_zero_still_raises() {
    let test_cases = [
        ConvertTestCase {
            description: "a divide on the left is always worked out",
            query: "SELECT (a / b) - n AS r FROM t",
            expected_sql: &["(((\"a\" // \"b\")) - \"n\") AS \"r\""],
            expected_types: &[PostgresType::BigInt],
        },
        ConvertTestCase {
            description: "a sum reads the same with the divide first",
            query: "SELECT n + (a / b) AS r FROM t",
            expected_sql: &["(((\"a\" // \"b\")) + \"n\") AS \"r\""],
            expected_types: &[PostgresType::BigInt],
        },
        ConvertTestCase {
            description: "a comparison turns round with its operands",
            query: "SELECT n < (a / b) AS r FROM t",
            expected_sql: &["(((\"a\" // \"b\")) > \"n\") AS \"r\""],
            expected_types: &[PostgresType::Boolean],
        },
        ConvertTestCase {
            description: "a list holds both operands of a subtraction",
            query: "SELECT n - (a / b) AS r FROM t",
            expected_sql: &[
                "list_transform([{'o0': \"n\", 'o1': ((\"a\" // \"b\"))}], lambda pg_held: (struct_extract(pg_held, 'o0') - struct_extract(pg_held, 'o1')))[1] AS \"r\"",
            ],
            expected_types: &[PostgresType::BigInt],
        },
        ConvertTestCase {
            description: "a literal divisor other than 0 cannot fail",
            query: "SELECT n - (a / 2) AS r FROM t",
            expected_sql: &["(\"n\" - ((\"a\" // CAST(2 AS BIGINT)))) AS \"r\""],
            expected_types: &[PostgresType::BigInt],
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(&format!("{FIXTURE}{}", test_case.query)).unwrap_or_else(|refusal| {
                panic!("{}: refused: {}", test_case.description, refusal.reason)
            });
        for expected in test_case.expected_sql {
            assert!(
                converted.sql.contains(expected),
                "{}: {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<PostgresType> = converted
            .columns
            .into_iter()
            .map(|(_, data_type)| data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

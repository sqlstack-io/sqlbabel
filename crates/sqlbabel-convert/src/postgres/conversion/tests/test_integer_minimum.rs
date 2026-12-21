//! INT4's minimum, which DuckDB reads as BIGINT when written bare, converted so INT4 arithmetic on it still overflows.

use crate::postgres::analysis::main::analyze::analyze;
use crate::postgres::conversion::models::PostgresType;
use crate::postgres::conversion::tests::test_convert::FIXTURE;
use crate::postgres::conversion::tests::test_types::ConvertTestCase;

#[test]
fn given_int4s_minimum_when_converted_then_duckdb_reads_it_as_integer() {
    let test_cases = [
        ConvertTestCase {
            description: "-2147483648 is cast to INTEGER, which DuckDB would read as BIGINT, so INT4 arithmetic on it still overflows; -2147483647 stays as written",
            query: "SELECT -2147483648 AS a, -2147483647 AS b FROM input",
            expected_sql: &[
                "CAST(-2147483648 AS INTEGER) AS \"a\"",
                "-2147483647 AS \"b\"",
            ],
            expected_types: &[PostgresType::Integer, PostgresType::Integer],
        },
        ConvertTestCase {
            description: "-2147483648 folded from an integer cast or as an int4range bound is cast to INTEGER too, so subtracting 1 overflows",
            query: "SELECT CAST(-2147483648 AS integer) - 1 AS a, '-2147483648'::int - 1 AS b, lower(int4range(-2147483648, 0)) - 1 AS c FROM input",
            expected_sql: &[
                "(CAST(-2147483648 AS INTEGER) - 1) AS \"a\"",
                "(CAST(-2147483648 AS INTEGER) - 1) AS \"b\"",
                "'value': CAST(-2147483648 AS INTEGER), 'step': 0}",
            ],
            expected_types: &[
                PostgresType::Integer,
                PostgresType::Integer,
                PostgresType::Integer,
            ],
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
                "{}: expected `{expected}` in {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<PostgresType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

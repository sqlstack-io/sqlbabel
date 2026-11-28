//! PostgreSQL statements converted to DuckDB, and the ones refused.

use crate::postgres::analysis::main::analyze::analyze;
use crate::postgres::conversion::models::PostgresType;

const FIXTURE: &str = "WITH input AS (SELECT * FROM (VALUES (1, CAST(-7 AS integer), CAST('a' AS text), \
     CAST(2.5 AS double precision))) AS input(ordinal, x1, s, d)) ";

/// A query over the fixture, text its DuckDB SQL must hold, and the result columns' types.
struct ConvertTestCase {
    description: &'static str,
    query: &'static str,
    expected_sql: &'static [&'static str],
    expected_types: &'static [PostgresType],
}

#[test]
fn given_a_query_over_the_fixture_when_converted_then_duckdb_sql_computes_as_postgres_does() {
    let test_cases = [
        ConvertTestCase {
            description: "ORDER BY puts NULLs last ascending and first descending",
            query: "SELECT x1 AS r FROM input ORDER BY ordinal, r DESC",
            expected_sql: &["ORDER BY \"ordinal\" ASC NULLS LAST, \"r\" DESC NULLS FIRST"],
            expected_types: &[PostgresType::Integer],
        },
        ConvertTestCase {
            description: "x % -1 is 0, where DuckDB overflows for the smallest integer",
            query: "SELECT x1 % -1 AS r FROM input",
            expected_sql: &["(\"x1\" * 0) AS \"r\""],
            expected_types: &[PostgresType::Integer],
        },
        ConvertTestCase {
            description: "round of a double rounds half to even, as C's rint",
            query: "SELECT round(d) AS r FROM input",
            expected_sql: &["round_even(\"d\", 0)"],
            expected_types: &[PostgresType::Double],
        },
        ConvertTestCase {
            description: "an integer shift takes its count modulo 32 and wraps",
            query: "SELECT x1 << 33 AS r FROM input",
            expected_sql: &["& 4294967295) << 1)"],
            expected_types: &[PostgresType::Integer],
        },
        ConvertTestCase {
            description: "text input of literals folds as PostgreSQL reads it: blanks trimmed, a binary prefix",
            query: "SELECT CAST('12' AS integer) AS r, ' 0b11 '::int8 AS b FROM input",
            expected_sql: &["SELECT 12 AS \"r\", CAST(3 AS BIGINT) AS \"b\""],
            expected_types: &[PostgresType::Integer, PostgresType::BigInt],
        },
        ConvertTestCase {
            description: "DOUBLE constants fold at convert time, to a value or PostgreSQL's error",
            query: "SELECT 1.5::float8 + 2::float8 AS r, 1e-300::float8 * 1e-300::float8 AS u FROM input",
            expected_sql: &[
                "CAST(3.5 AS DOUBLE) AS \"r\"",
                "CAST(error('value out of range: underflow') AS DOUBLE) AS \"u\"",
            ],
            expected_types: &[PostgresType::Double, PostgresType::Double],
        },
        ConvertTestCase {
            description: "gcd of numeric literals folds at the wider scale",
            query: "SELECT gcd(7, 2.5) AS r FROM input",
            expected_sql: &["CAST(0.5 AS DECIMAL(38, 1)) AS \"r\""],
            expected_types: &[PostgresType::Numeric {
                precision: 1,
                scale: 1,
                declared: false,
            }],
        },
        ConvertTestCase {
            description: "pg_typeof folds to the type PostgreSQL resolves: smallint + smallint stays smallint",
            query: "SELECT pg_typeof(1::smallint + 1::smallint) AS r FROM input",
            expected_sql: &["SELECT 'smallint' AS \"r\""],
            expected_types: &[PostgresType::Text],
        },
        ConvertTestCase {
            description: "bit string literals are DuckDB BIT, written out as their digits",
            query: "SELECT B'101' & B'011' AS r, X'1F' AS h FROM input",
            expected_sql: &[
                "CAST((CAST('101' AS BIT) & CAST('011' AS BIT)) AS VARCHAR) AS \"r\"",
                "CAST(CAST('00011111' AS BIT) AS VARCHAR) AS \"h\"",
            ],
            expected_types: &[
                PostgresType::Bit { varying: false },
                PostgresType::Bit { varying: false },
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

#[test]
fn given_text_cast_to_bit_varying_when_converted_then_it_relies_on_the_empty_bit_string_divergence()
{
    let converted = analyze(&format!(
        "{FIXTURE}SELECT CAST(s AS bit varying) AS r FROM input"
    ))
    .unwrap_or_else(|refusal| panic!("refused: {}", refusal.reason));

    assert_eq!(
        converted
            .provenance
            .divergences
            .get("empty_bit_string")
            .map(|constructs| constructs.iter().cloned().collect::<Vec<_>>()),
        Some(vec!["cast:VARBIT".to_owned()])
    );
    assert!(converted.sql.contains("error('empty_bit_string: "));
}

#[test]
fn given_an_unconverted_function_or_empty_bit_string_when_converted_then_the_refusal_names_its_construct()
 {
    let test_cases = [
        (
            "acos of a double has no rule",
            "SELECT acos(d) AS r FROM input",
            "fn:ACOS",
        ),
        (
            "an operator is named by its node",
            "SELECT 2.5 ^ 2.5 AS r FROM input",
            "node:operator",
        ),
        (
            "an empty bit string literal",
            "SELECT CAST('' AS bit varying) AS r FROM input",
            "cast:VARBIT",
        ),
    ];
    for (description, query, expected_construct) in test_cases {
        let refusal = analyze(&format!("{FIXTURE}{query}")).expect_err(description);
        assert_eq!(
            refusal
                .construct
                .map(|construct| construct.key())
                .as_deref(),
            Some(expected_construct),
            "{description}"
        );
    }
}

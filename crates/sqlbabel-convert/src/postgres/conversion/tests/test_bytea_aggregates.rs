//! PostgreSQL `string_agg` of `bytea` converted to DuckDB, which joins the values' hex digits, and its mixed-kind calls refused.

use sqlbabel_diagnostics::refusals::models::RefusalCategory;

use crate::postgres::analysis::main::analyze::analyze;
use crate::postgres::conversion::models::PostgresType;
use crate::postgres::conversion::tests::test_convert::FIXTURE;
use crate::postgres::conversion::tests::test_types::{CategoryTestCase, ConvertTestCase};

#[test]
fn given_string_agg_of_bytea_when_converted_then_it_joins_hex_digits_in_the_bytes_own_order() {
    let test_cases = [
        ConvertTestCase {
            description: "string_agg of bytea joins hex digits ordered by the bytes themselves, a multi-byte separator with a high byte included, and an unordered call is guarded",
            query: "SELECT string_agg(CAST(s AS bytea), '\\xff2c'::bytea ORDER BY CAST(s AS bytea) DESC) AS a, string_agg(CAST(s AS bytea), '\\x00') AS b FROM input",
            expected_sql: &[
                "SELECT unhex(string_agg(hex((CASE WHEN",
                "hex(CAST('\\xFF,' AS BLOB)) ORDER BY (CASE WHEN",
                "END) DESC NULLS FIRST)) AS \"a\"",
                "aggregate_row_order: the aggregate reads rows holding different values in an order neither engine fixes') AS BLOB) ELSE unhex(string_agg(hex((CASE WHEN",
                "hex(CAST('\\x00' AS BLOB)))) END) AS \"b\"",
            ],
            expected_types: &[PostgresType::Bytea, PostgresType::Bytea],
        },
        ConvertTestCase {
            description: "string_agg of bytea with a separator per row joins each row's separator before its value but the first",
            query: "SELECT string_agg(CAST(s AS bytea), CAST(s AS bytea) ORDER BY x1) AS r FROM input",
            expected_sql: &[
                "ELSE unhex(array_to_string(list_transform(list({'v': hex((CASE WHEN",
                "} ORDER BY \"x1\" ASC NULLS LAST) FILTER (WHERE (CASE WHEN",
                "lambda e, i: CASE WHEN i = 1 THEN e['v'] ELSE coalesce(e['s'], '') || e['v'] END), ''))",
            ],
            expected_types: &[PostgresType::Bytea],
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
fn given_string_agg_of_bytea_and_text_mixed_when_converted_then_it_is_refused_as_postgresql_has_no_overload()
 {
    let test_cases = [
        CategoryTestCase {
            description: "string_agg of bytea with a text separator, which PostgreSQL has no overload for",
            query: "SELECT string_agg(CAST(s AS bytea), s ORDER BY x1) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "string_agg of text with a bytea separator, which PostgreSQL has no overload for",
            query: "SELECT string_agg(s, CAST(s AS bytea) ORDER BY x1) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
    ];
    for test_case in test_cases {
        let refusal =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect_err(test_case.description);

        assert_eq!(
            refusal.category, test_case.expected_category,
            "{}",
            test_case.description
        );
    }
}

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::floats::main::exact_float_sum::exact_float_sum;
use crate::floats::tests::test_types::ExactSumTestCase;

/// A converted SQRT, whose aggregate inside a lambda body raises in DuckDB 2.0 (duckdb/duckdb#27720).
const SQRT_IN_A_LAMBDA: &str = "list_transform([f], lambda x: sqrt(x))[1]";

#[test]
fn given_a_value_holding_a_lambda_when_summed_exactly_then_duckdb_returns_the_sum() {
    let test_cases = [
        ExactSumTestCase {
            description: "the grouped sum of square roots of 1, 4 and 9",
            value: SQRT_IN_A_LAMBDA,
            over: "",
            expected_sum: 6.0,
        },
        ExactSumTestCase {
            description: "the same sum over a window",
            value: SQRT_IN_A_LAMBDA,
            over: " OVER (PARTITION BY g)",
            expected_sum: 6.0,
        },
    ];
    let connection = duckdb::Connection::open_in_memory().expect("DuckDB opens");
    for test_case in test_cases {
        let sql = format!(
            "SELECT {} FROM (VALUES ('a', 1.0::DOUBLE), ('a', 4.0), ('a', 9.0)) AS t(g, f)",
            exact_float_sum(
                test_case.value,
                "",
                test_case.over,
                &ProvenanceLog::default()
            )
        );
        let sum: f64 = connection
            .query_row(&sql, [], |row| row.get(0))
            .unwrap_or_else(|error| panic!("{}: {error}", test_case.description));
        assert_eq!(sum, test_case.expected_sum, "{}", test_case.description);
    }
}

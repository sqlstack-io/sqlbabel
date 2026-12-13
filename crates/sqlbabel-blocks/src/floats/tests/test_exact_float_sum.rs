use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::floats::main::exact_float_sum::exact_float_sum;

#[test]
fn given_a_value_holding_a_lambda_when_summed_exactly_then_duckdb_returns_the_sum() {
    // The shape a converted SQRT takes; DuckDB 2.0 raises an internal error for an aggregate of it inside a lambda's body (duckdb/duckdb#27720).
    let value = "list_transform([f], lambda x: sqrt(x))[1]";
    let connection = duckdb::Connection::open_in_memory().expect("DuckDB opens");
    for over in ["", " OVER (PARTITION BY g)"] {
        let sql = format!(
            "SELECT {} FROM (VALUES ('a', 1.0::DOUBLE), ('a', 4.0), ('a', 9.0)) AS t(g, f)",
            exact_float_sum(value, "", over, &ProvenanceLog::default())
        );
        let sum: f64 = connection
            .query_row(&sql, [], |row| row.get(0))
            .unwrap_or_else(|error| panic!("the sum{over} evaluates: {error}"));
        assert_eq!(sum, 6.0, "the sum{over} of 1, 2 and 3");
    }
}

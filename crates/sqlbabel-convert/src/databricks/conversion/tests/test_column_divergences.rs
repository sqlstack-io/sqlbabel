//! The result columns a Databricks query's divergences name: only those whose own values may differ.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::tests::test_types::ColumnDivergenceTestCase;

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_a_last_place_function_in_one_result_column_when_converted_then_only_that_column_relies_on_it()
 {
    let test_cases = [
        ColumnDivergenceTestCase {
            fixture: FIXTURE,
            description: "each function's divergence names only its own column",
            query: "SELECT sin(x1) AS a, x1 * 2 AS b, ln(x1) AS c FROM input",
            expected_columns: &[("ln_last_place", &[2]), ("sin_last_place", &[0])],
        },
        ColumnDivergenceTestCase {
            fixture: FIXTURE,
            description: "a function nested in a column's expression still names that column",
            query: "SELECT x1 AS a, pow(sin(x1), 2) AS b FROM input",
            expected_columns: &[("pow_last_place", &[1]), ("sin_last_place", &[1])],
        },
        ColumnDivergenceTestCase {
            fixture: FIXTURE,
            description: "a function only in WHERE names no column",
            query: "SELECT x1 AS a FROM input WHERE sin(x1) > 0",
            expected_columns: &[],
        },
        ColumnDivergenceTestCase {
            fixture: "WITH input AS (SELECT * FROM VALUES (1, CAST(1 AS DOUBLE)) AS input(ordinal, x1)) ",
            description: "a function only in a WHERE subquery names no column, whatever its own position",
            query: "SELECT ordinal AS a, ordinal AS b FROM input WHERE x1 IN (SELECT stddev_samp(v) AS s FROM VALUES (CAST(1 AS DOUBLE)), (CAST(3 AS DOUBLE)) AS t(v))",
            expected_columns: &[],
        },
        ColumnDivergenceTestCase {
            fixture: "WITH input AS (SELECT * FROM VALUES (1, CAST(1 AS DOUBLE)) AS input(ordinal, x1)) ",
            description: "a function in a select item's subquery names that item's column",
            query: "SELECT ordinal AS a, x1 IN (SELECT stddev_samp(v) AS s FROM VALUES (CAST(1 AS DOUBLE)), (CAST(3 AS DOUBLE)) AS t(v)) AS b FROM input",
            expected_columns: &[("moment_spread", &[1])],
        },
        ColumnDivergenceTestCase {
            fixture: "WITH input AS (SELECT * FROM VALUES (1, sin(CAST(0.5 AS DOUBLE))) AS input(ordinal, x1)) ",
            description: "a function in a fixture cell names every column, as any may read the cell",
            query: "SELECT 1 AS a, x1 AS b FROM input",
            expected_columns: &[("sin_last_place", &[0, 1])],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{}{}", test_case.fixture, test_case.query))
            .expect("the query converts");
        let actual: Vec<(&str, Vec<usize>)> = converted
            .provenance
            .column_divergences
            .iter()
            .map(|(id, columns)| (id.as_str(), columns.iter().copied().collect()))
            .collect();
        assert_eq!(
            actual,
            test_case
                .expected_columns
                .iter()
                .map(|(id, columns)| (*id, columns.to_vec()))
                .collect::<Vec<_>>(),
            "{}",
            test_case.description
        );
    }
}

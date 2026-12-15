//! The statistical aggregates: DuckDB's aggregate of the same name, whose FLOAT64 last bits may differ, and only the result columns that read one relying on that.

use crate::bigquery::analysis::main::analyze::analyze;
use crate::bigquery::conversion::main::with_float_sum_any_order::with_float_sum_any_order;
use crate::bigquery::conversion::tests::test_types::{
    ColumnDivergenceTestCase, ConvertTestCase, RefuseTestCase,
};

const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST(-7 AS INT64) AS x1, CAST(2.5 AS FLOAT64) AS f \
     UNION ALL SELECT 2, CAST(NULL AS INT64), CAST('NaN' AS FLOAT64)) ";

#[test]
fn given_a_statistical_aggregate_when_converted_then_duckdb_computes_it_guarded_only_where_it_must_be()
 {
    let test_cases = [
        ConvertTestCase {
            description: "VAR_POP of INT64 can be neither infinite nor NaN, so it is DuckDB's var_pop alone",
            query: "SELECT VAR_POP(x1) AS r FROM input",
            expected_select: "SELECT var_pop(\"x1\") AS \"r\" FROM",
        },
        ConvertTestCase {
            description: "VARIANCE is the sample variance, as STDDEV is the sample deviation",
            query: "SELECT VARIANCE(x1) AS v, STDDEV(x1) AS s FROM input",
            expected_select: "SELECT var_samp(\"x1\") AS \"v\", stddev_samp(\"x1\") AS \"s\" FROM",
        },
        ConvertTestCase {
            description: "an aggregate of FLOAT64 is NaN where a value is infinite or NaN, as BigQuery documents and DuckDB's var_pop of one NaN is not, and raises where finite values give no finite result",
            query: "SELECT VAR_POP(f) AS r FROM input",
            expected_select: "(CASE WHEN NOT bool_and(isfinite(\"f\")) THEN var_pop(\"f\") + CAST('NaN' AS DOUBLE) WHEN NOT isfinite(var_pop(\"f\")) THEN error(",
        },
        ConvertTestCase {
            description: "a finite literal can be neither infinite nor NaN, so its aggregate is unguarded",
            query: "SELECT STDDEV_POP(2.5) AS s FROM input",
            expected_select: "SELECT stddev_pop(CAST(2.5 AS DOUBLE)) AS \"s\" FROM",
        },
        ConvertTestCase {
            description: "CORR is NULL over fewer than two pairs, where DuckDB's corr is NaN, and raises at a zero covariance",
            query: "SELECT CORR(x1, x1) AS r FROM input",
            expected_select: "(CASE WHEN covar_samp(\"x1\", \"x1\") = 0 THEN error(",
        },
        ConvertTestCase {
            description: "a variance of DISTINCT FLOAT64 values squares each deviation, so it is DuckDB's whichever of -0.0 and 0.0 DISTINCT keeps",
            query: "SELECT VAR_POP(DISTINCT f) AS r FROM input",
            expected_select: "THEN var_pop(DISTINCT \"f\") + CAST('NaN' AS DOUBLE)",
        },
        ConvertTestCase {
            description: "a window keeps its OVER on every aggregate of the guard",
            query: "SELECT VAR_SAMP(f) OVER (ORDER BY ordinal) AS r FROM input",
            expected_select: "bool_and(isfinite(\"f\")) OVER (ORDER BY \"ordinal\" NULLS FIRST)",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));

        assert!(
            converted.sql.contains(test_case.expected_select),
            "{}: {}",
            test_case.description,
            converted.sql
        );
    }
}

#[test]
fn given_a_floating_total_when_any_order_is_allowed_then_only_that_conversion_drops_the_guard() {
    let test_cases = [
        ConvertTestCase {
            description: "FLOAT64 sum",
            query: "SELECT SUM(f) AS r FROM input",
            expected_select: "SELECT SUM(\"f\") AS \"r\" FROM",
        },
        ConvertTestCase {
            description: "INT64 average preserves DISTINCT",
            query: "SELECT AVG(DISTINCT x1) AS r FROM input",
            expected_select: "SELECT AVG(DISTINCT \"x1\") AS \"r\" FROM",
        },
        ConvertTestCase {
            description: "FLOAT64 average preserves its frame",
            query: "SELECT AVG(f) OVER (ORDER BY ordinal) AS r FROM input",
            expected_select: "SELECT AVG(\"f\") OVER (ORDER BY \"ordinal\" NULLS FIRST) AS \"r\" FROM",
        },
    ];
    for test_case in test_cases {
        let query = format!("{FIXTURE}{}", test_case.query);
        let approximate =
            with_float_sum_any_order(true, || analyze(&query)).expect(test_case.description);
        assert!(
            approximate.sql.contains(test_case.expected_select),
            "{}: {}",
            test_case.description,
            approximate.sql
        );
        assert!(
            approximate
                .provenance
                .divergences
                .contains_key("float_sum_any_order"),
            "{}",
            test_case.description
        );
        let guarded = analyze(&query).expect(test_case.description);
        assert!(
            guarded.sql.contains("float_sum_order:"),
            "{}",
            test_case.description
        );
        assert!(
            guarded
                .provenance
                .divergences
                .contains_key("float_sum_order"),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_aggregate_of_numeric_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "AVG of NUMERIC returns an exact NUMERIC, whose rounding no recording shows",
            query: "SELECT AVG(CAST(x1 AS NUMERIC)) AS r FROM input",
            expected_construct: "fn:AVG",
            expected_reason: "no rule converts AVG of NUMERIC",
        },
        RefuseTestCase {
            description: "VAR_POP of NUMERIC, which BigQuery sums exactly and DuckDB as doubles",
            query: "SELECT VAR_POP(CAST(x1 AS NUMERIC)) AS r FROM input",
            expected_construct: "fn:VAR_POP",
            expected_reason: "no rule converts VAR_POP of NUMERIC",
        },
    ];
    for test_case in test_cases {
        let refusal =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect_err(test_case.description);

        assert_eq!(
            refusal
                .construct
                .map(|construct| construct.key())
                .as_deref(),
            Some(test_case.expected_construct),
            "{}",
            test_case.description
        );
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}

#[test]
fn given_a_float_aggregate_in_one_result_column_when_converted_then_only_the_columns_reading_it_may_differ()
 {
    let test_cases = [
        ColumnDivergenceTestCase {
            description: "only the aggregate's own column",
            query: "SELECT VAR_POP(x1) AS a, SQRT(MAX(x1)) AS b FROM input",
            expected_columns: &[0],
        },
        ColumnDivergenceTestCase {
            description: "an aggregate only in HAVING names no column",
            query: "SELECT COUNT(*) AS a FROM input HAVING VAR_POP(x1) < 0",
            expected_columns: &[],
        },
        ColumnDivergenceTestCase {
            description: "an aggregate in a subquery read in FROM names every column",
            query: "SELECT a, b FROM (SELECT VAR_POP(x1) AS a, 1 AS b FROM input)",
            expected_columns: &[0, 1],
        },
        ColumnDivergenceTestCase {
            description: "a star's replaced column names only itself",
            query: "SELECT * REPLACE (VAR_POP(x1) AS x1) FROM (SELECT 1 AS ordinal, x1, 'a' AS s FROM input) GROUP BY ordinal, s",
            expected_columns: &[1],
        },
        ColumnDivergenceTestCase {
            description: "an aggregate in a branch of a UNION names every column",
            query: "SELECT VAR_POP(f) AS a, 1 AS b FROM input UNION ALL SELECT 1.5, 2",
            expected_columns: &[0, 1],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        let columns: Vec<usize> = converted
            .provenance
            .column_divergences
            .get("float_aggregate_order")
            .map(|columns| columns.iter().copied().collect())
            .unwrap_or_default();

        assert_eq!(
            columns, test_case.expected_columns,
            "{}",
            test_case.description
        );
    }
}

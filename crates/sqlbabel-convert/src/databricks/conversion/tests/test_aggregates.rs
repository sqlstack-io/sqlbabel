//! Databricks aggregates whose result depends on how rows are ordered: LISTAGG and STRING_AGG within a group, and FIRST and LAST.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::models::DatabricksType;
use crate::databricks::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_an_order_dependent_aggregate_when_converted_then_duckdb_orders_or_raises_as_databricks_does()
 {
    let test_cases = [
        ConvertTestCase {
            description: "LISTAGG DISTINCT WITHIN GROUP ordered by its own value, and STRING_AGG without a delimiter",
            query: "SELECT listagg(DISTINCT s, '|') WITHIN GROUP (ORDER BY s DESC) AS l, \
                    string_agg(s) WITHIN GROUP (ORDER BY s) AS g FROM input",
            expected_sql: &[
                "string_agg(DISTINCT \"s\", '|' ORDER BY \"s\" DESC) AS \"l\"",
                "string_agg(\"s\", '' ORDER BY \"s\") AS \"g\"",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::String],
        },
        ConvertTestCase {
            description: "FIRST as an aggregate counts a NULL as a value, so a NULL beside a value raises",
            query: "SELECT first(x1) AS r FROM input",
            expected_sql: &[
                "WHEN count(DISTINCT \"x1\") <= 1 AND (count(\"x1\") = 0 OR count(\"x1\") = count(*)) THEN min(\"x1\")",
                "first_last_order",
            ],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "LAST with TRUE skips NULLs, so only several distinct values raise",
            query: "SELECT last(s, true) AS r FROM input",
            expected_sql: &["(CASE WHEN count(DISTINCT \"s\") <= 1 THEN min(\"s\") ELSE"],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "VAR_POP updates Spark's count, mean and second moment row by row, NULL over no rows",
            query: "SELECT var_pop(x1) AS v FROM input",
            expected_sql: &[
                "list_reduce(list(CAST(\"x1\" AS DOUBLE)) FILTER (WHERE CAST(\"x1\" AS DOUBLE) IS NOT NULL), lambda total, element: \
                 [(total[1] + CAST(1 AS DOUBLE)), total[2] + (element - total[2]) / (total[1] + CAST(1 AS DOUBLE)), \
                 total[3] + (element - total[2]) * ((element - total[2]) - (element - total[2]) / (total[1] + CAST(1 AS DOUBLE)))]",
                "lambda slot: CASE WHEN slot[1] <= 0 THEN NULL ELSE slot[3] / slot[1] END)[1] AS \"v\"",
            ],
            expected_types: &[DatabricksType::Double],
        },
        ConvertTestCase {
            description: "VAR_SAMP sums squared deviations from the mean and divides by one less than the count",
            query: "SELECT var_samp(x1) AS v FROM input",
            expected_sql: &[
                "list_transform([list(CAST(\"x1\" AS DOUBLE)) FILTER (WHERE CAST(\"x1\" AS DOUBLE) IS NOT NULL)], lambda slot: \
                 list_transform([list_avg(slot)], lambda total: CASE WHEN len(slot) > 1 THEN \
                 list_sum(list_transform(slot, lambda element: (element - total) * (element - total))) / (len(slot) - 1) END)[1])[1] AS \"v\"",
            ],
            expected_types: &[DatabricksType::Double],
        },
        ConvertTestCase {
            description: "STD, an alias of STDDEV_SAMP, takes the square root of the sample variance",
            query: "SELECT std(x1) AS v FROM input",
            expected_sql: &[
                "CASE WHEN len(slot) > 1 THEN sqrt(list_sum(",
                ") / (len(slot) - 1)) END",
            ],
            expected_types: &[DatabricksType::Double],
        },
        ConvertTestCase {
            description: "STDDEV_POP divides by the count and is 0 over one row",
            query: "SELECT stddev_pop(x1) AS v FROM input",
            expected_sql: &[
                "CASE WHEN len(slot) > 0 THEN sqrt(list_sum(",
                ") / len(slot)) END",
            ],
            expected_types: &[DatabricksType::Double],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        for expected in test_case.expected_sql {
            assert!(
                converted.sql.contains(expected),
                "{}: {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<DatabricksType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_an_order_dependent_aggregate_no_rule_orders_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "LISTAGG ordered by another key, whose ties leave the order of the text to the engine",
            query: "SELECT listagg(s, ',') WITHIN GROUP (ORDER BY x1) AS r FROM input",
            expected_reason: "ordered by its own value",
        },
        RefuseTestCase {
            description: "LISTAGG of an INT, which Databricks casts to text",
            query: "SELECT listagg(x1, ',') WITHIN GROUP (ORDER BY x1) AS r FROM input",
            expected_reason: "LISTAGG of INT",
        },
        RefuseTestCase {
            description: "VAR_POP with DISTINCT, whose order of distinct values no recording shows",
            query: "SELECT var_pop(DISTINCT x1) AS r FROM input",
            expected_reason: "no rule converts VAR_POP of INT with DISTINCT",
        },
        RefuseTestCase {
            description: "VAR_POP over a window, which no rule converts",
            query: "SELECT var_pop(x1) OVER (ORDER BY ordinal) AS r FROM input",
            expected_reason: "as a window function",
        },
        RefuseTestCase {
            description: "STDDEV with DISTINCT, whose two passes over distinct values no recording shows",
            query: "SELECT stddev(DISTINCT x1) AS r FROM input",
            expected_reason: "no rule converts STDDEV of INT with DISTINCT",
        },
        RefuseTestCase {
            description: "VARIANCE over a window, which no rule converts",
            query: "SELECT variance(x1) OVER (ORDER BY ordinal) AS r FROM input",
            expected_reason: "as a window function",
        },
    ];
    for test_case in test_cases {
        let reason = analyze(&format!("{FIXTURE}{}", test_case.query))
            .expect_err(test_case.description)
            .reason;
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
}

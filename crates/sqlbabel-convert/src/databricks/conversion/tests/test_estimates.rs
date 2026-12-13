//! APPROX_COUNT_DISTINCT, APPROX_PERCENTILE, PERCENTILE_APPROX and APPROX_TOP_K, whose estimates convert to exact values and declare their bounds.

use std::collections::BTreeSet;

use sqlbabel_diagnostics::provenance::models::Estimate;

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::tests::test_types::{EstimateTestCase, RefuseTestCase};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_an_approximate_aggregate_when_converted_then_it_computes_exactly_and_declares_its_bound() {
    let test_cases = [
        EstimateTestCase {
            description: "APPROX_COUNT_DISTINCT without a relative standard deviation, the page's 0.05",
            query: "SELECT approx_count_distinct(x1) AS r FROM input",
            expected_sql: "count(DISTINCT \"x1\") AS \"r\"",
            expected_estimate: Estimate::CountDistinct {
                relative_sd: "0.05".to_owned(),
            },
        },
        EstimateTestCase {
            description: "APPROX_COUNT_DISTINCT with a relative standard deviation written as a decimal",
            query: "SELECT approx_count_distinct(s, 0.01) AS r FROM input",
            expected_sql: "count(DISTINCT \"s\") AS \"r\"",
            expected_estimate: Estimate::CountDistinct {
                relative_sd: "0.01".to_owned(),
            },
        },
        EstimateTestCase {
            description: "APPROX_COUNT_DISTINCT with FILTER, which counts only the rows it keeps",
            query: "SELECT approx_count_distinct(x1) FILTER (WHERE ordinal > 1) AS r FROM input",
            expected_sql: "count(DISTINCT (CASE WHEN",
            expected_estimate: Estimate::CountDistinct {
                relative_sd: "0.05".to_owned(),
            },
        },
        EstimateTestCase {
            description: "APPROX_PERCENTILE without an accuracy, the page's 10000",
            query: "SELECT approx_percentile(x1, 0.5) AS r FROM input",
            expected_sql: "quantile_disc(\"x1\", 0.5) AS \"r\"",
            expected_estimate: Estimate::Percentile {
                fractions: vec!["0.5".to_owned()],
                accuracy: "10000".to_owned(),
            },
        },
        EstimateTestCase {
            description: "PERCENTILE_APPROX, its synonym, with an accuracy",
            query: "SELECT percentile_approx(x1, 0.75, 50) AS r FROM input",
            expected_sql: "quantile_disc(\"x1\", 0.75) AS \"r\"",
            expected_estimate: Estimate::Percentile {
                fractions: vec!["0.75".to_owned()],
                accuracy: "50".to_owned(),
            },
        },
        EstimateTestCase {
            description: "APPROX_PERCENTILE of an ARRAY of fractions, an ARRAY of percentiles in their order",
            query: "SELECT approx_percentile(x1, array(0.25, 0.75), 100) AS r FROM input",
            expected_sql: "quantile_disc(\"x1\", [0.25, 0.75])",
            expected_estimate: Estimate::Percentile {
                fractions: vec!["0.25".to_owned(), "0.75".to_owned()],
                accuracy: "100".to_owned(),
            },
        },
        EstimateTestCase {
            description: "APPROX_TOP_K with k and maxItemsTracked 10, read by LATERAL VIEW inline from a derived table, raising past the 12 items a 16-slot sketch keeps exactly",
            query: "SELECT t.item, t.cnt, a.n FROM (SELECT approx_top_k(x1, 2, 10) AS est, count(*) AS n FROM input) a \
                    LATERAL VIEW inline(a.est) t AS item, cnt",
            expected_sql: "cardinality(histogram({'v': \"x1\"})) > 12 AND",
            expected_estimate: Estimate::TopK {
                k: "2".to_owned(),
                max_items: "10".to_owned(),
            },
        },
        EstimateTestCase {
            description: "APPROX_TOP_K of a STRING without k or maxItemsTracked, the page's 5 and 10000",
            query: "SELECT t.item FROM (SELECT approx_top_k(s) AS est FROM input) a LATERAL VIEW inline(a.est) t AS item, cnt",
            expected_sql: "1, 5)",
            expected_estimate: Estimate::TopK {
                k: "5".to_owned(),
                max_items: "10000".to_owned(),
            },
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));

        assert!(
            converted.sql.contains(test_case.expected_sql),
            "{}: {}",
            test_case.description,
            converted.sql
        );
        assert_eq!(
            converted.provenance.estimates,
            BTreeSet::from([test_case.expected_estimate]),
            "{}",
            test_case.description
        );
        assert!(
            converted
                .provenance
                .column_divergences
                .get("estimate")
                .is_some_and(|columns| columns.contains(&0)),
            "{}: {:?}",
            test_case.description,
            converted.provenance.column_divergences
        );
    }
}

#[test]
fn given_an_approximate_aggregate_outside_its_rule_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "APPROX_COUNT_DISTINCT with a relative standard deviation Databricks rejects, leaving fewer than 4 register bits",
            query: "SELECT approx_count_distinct(x1, 0.4) AS r FROM input",
            expected_reason: "a relative standard deviation Databricks rejects",
        },
        RefuseTestCase {
            description: "APPROX_COUNT_DISTINCT with a relative standard deviation of zero, which no sketch reaches",
            query: "SELECT approx_count_distinct(x1, 0.0) AS r FROM input",
            expected_reason: "a relative standard deviation Databricks rejects",
        },
        RefuseTestCase {
            description: "APPROX_COUNT_DISTINCT with a relative standard deviation written with an exponent, whose bound no decimal states",
            query: "SELECT approx_count_distinct(x1, 1e-2) AS r FROM input",
            expected_reason: "written as a decimal",
        },
        RefuseTestCase {
            description: "APPROX_COUNT_DISTINCT with a relative standard deviation read from a column",
            query: "SELECT approx_count_distinct(x1, CAST(ordinal AS DOUBLE) / 100) AS r FROM input",
            expected_reason: "written as a decimal",
        },
        RefuseTestCase {
            description: "APPROX_COUNT_DISTINCT as a window, whose estimate covers each frame",
            query: "SELECT approx_count_distinct(x1) OVER (ORDER BY ordinal) AS r FROM input",
            expected_reason: "as a window function",
        },
        RefuseTestCase {
            description: "APPROX_PERCENTILE of a fraction typed INT, which Databricks rejects",
            query: "SELECT approx_percentile(x1, CAST(-7 AS INT)) AS r FROM input",
            expected_reason: "a fraction typed INT, which Databricks rejects",
        },
        RefuseTestCase {
            description: "APPROX_PERCENTILE of an ARRAY of integer fractions, which Databricks rejects",
            query: "SELECT approx_percentile(x1, array(0, 1)) AS r FROM input",
            expected_reason: "a fraction typed INT, which Databricks rejects",
        },
        RefuseTestCase {
            description: "APPROX_PERCENTILE of an ARRAY<INT> cast, which Databricks rejects",
            query: "SELECT approx_percentile(x1, CAST(array(1, 2, 3) AS ARRAY<INT>)) AS r FROM input",
            expected_reason: "an array of integer fractions, which Databricks rejects",
        },
        RefuseTestCase {
            description: "APPROX_PERCENTILE of a column fraction, which Databricks rejects",
            query: "SELECT approx_percentile(x1, x1) AS r FROM input",
            expected_reason: "a column fraction",
        },
        RefuseTestCase {
            description: "APPROX_PERCENTILE of a NULL fraction, which Databricks rejects",
            query: "SELECT approx_percentile(x1, NULL) AS r FROM input",
            expected_reason: "a NULL fraction",
        },
        RefuseTestCase {
            description: "APPROX_PERCENTILE of a fraction past 1, which Databricks rejects",
            query: "SELECT approx_percentile(x1, 1.5) AS r FROM input",
            expected_reason: "outside 0 to 1",
        },
        RefuseTestCase {
            description: "APPROX_PERCENTILE of a fraction written with an exponent, which is a DOUBLE",
            query: "SELECT approx_percentile(x1, 5e-1) AS r FROM input",
            expected_reason: "fractions written as decimals",
        },
        RefuseTestCase {
            description: "APPROX_PERCENTILE of an accuracy of zero, which Databricks rejects",
            query: "SELECT approx_percentile(x1, 0.5, 0) AS r FROM input",
            expected_reason: "not positive",
        },
        RefuseTestCase {
            description: "APPROX_PERCENTILE of an accuracy read from a column",
            query: "SELECT approx_percentile(x1, 0.5, ordinal) AS r FROM input",
            expected_reason: "written as an INT literal",
        },
        RefuseTestCase {
            description: "APPROX_PERCENTILE of a DOUBLE, whose estimate Databricks computes in doubles",
            query: "SELECT approx_percentile(CAST(x1 AS DOUBLE), 0.5) AS r FROM input",
            expected_reason: "only integers up to INT",
        },
        RefuseTestCase {
            description: "APPROX_PERCENTILE as a window, whose estimate covers each frame",
            query: "SELECT approx_percentile(x1, 0.5) OVER (ORDER BY ordinal) AS r FROM input",
            expected_reason: "APPROX_PERCENTILE",
        },
        RefuseTestCase {
            description: "APPROX_TOP_K as the statement's result, which no rule writes as Databricks returns it",
            query: "SELECT approx_top_k(x1) AS r FROM input",
            expected_reason: "no rule writes the ARRAY<STRUCT<item: INT, count: BIGINT>> result column `r`",
        },
        RefuseTestCase {
            description: "APPROX_TOP_K tracking fewer items than k, which Databricks rejects",
            query: "SELECT t.item FROM (SELECT approx_top_k(x1, 5, 3) AS est FROM input) a LATERAL VIEW inline(a.est) t AS item, cnt",
            expected_reason: "tracking fewer items than k",
        },
        RefuseTestCase {
            description: "APPROX_TOP_K of k zero, which Databricks rejects",
            query: "SELECT t.item FROM (SELECT approx_top_k(x1, 0) AS est FROM input) a LATERAL VIEW inline(a.est) t AS item, cnt",
            expected_reason: "not positive",
        },
        RefuseTestCase {
            description: "APPROX_TOP_K of a DOUBLE, whose items no recording shows",
            query: "SELECT t.item FROM (SELECT approx_top_k(CAST(x1 AS DOUBLE)) AS est FROM input) a LATERAL VIEW inline(a.est) t AS item, cnt",
            expected_reason: "only integers, STRING, BOOLEAN and DATE",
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

use std::time::Duration;

use crate::analysis::models::PipelineConverter;
use crate::analysis::tests::helpers::{timed_conversion, unpacking_query};
use crate::analysis::tests::test_types::{
    CompositionTestCase, LargeLiteralTestCase, MetricBindingTestCase,
};

/// The least base time growth is measured from, so tiny timings do not swing the ratio.
const TIMING_FLOOR: Duration = Duration::from_millis(50);

#[test]
fn given_metric_inputs_when_rebuilding_then_only_bind_supported_literal_programs() {
    let test_cases = [
        MetricBindingTestCase {
            description: "literal rows can be inlined without setup facts",
            expression: "CAST('sample' AS VARCHAR)",
            expected_bound: true,
        },
        MetricBindingTestCase {
            description: "a computed setup value cannot supply a literal receipt",
            expression: "UPPER('sample')",
            expected_bound: false,
        },
    ];
    for test_case in test_cases {
        let body = format!(
            "SELECT 1 AS ordinal, {} AS x UNION ALL SELECT 2 AS ordinal, CAST('' AS VARCHAR) AS x",
            test_case.expression
        );
        let source = serde_json::json!({
            "source_setup": [format!("CREATE TABLE samples AS {body}")],
            "source_sql": format!("WITH input AS (\n  {body}\n)\nSELECT SNOWFLAKE.CORE.BLANK_COUNT(SELECT x FROM samples) AS r"),
        });
        for writer in ["databricks", "bigquery"] {
            assert_eq!(
                PipelineConverter::metric_binding(&source, writer).is_some(),
                test_case.expected_bound,
                "{writer}: {}",
                test_case.description
            );
        }
    }
}

#[test]
#[ignore = "timing"]
fn given_composed_variant_text_when_converting_then_sql_and_time_grow_linearly() {
    let test_cases = [
        CompositionTestCase {
            description: "one column, text written through nested PARSE_JSON and TO_VARCHAR",
            columns: 1,
            depths: [1, 4, 8],
            expected_max_time_ratio: 16,
        },
        CompositionTestCase {
            description: "sixteen columns of flattened elements, as staging models unpack them",
            columns: 16,
            depths: [1, 2, 3],
            expected_max_time_ratio: 6,
        },
    ];
    for test_case in test_cases {
        let [(low, low_time), (middle, _), (high, high_time)] = test_case.depths.map(|depth| {
            let (sql, elapsed) = timed_conversion(&unpacking_query(test_case.columns, depth));
            let sql = sql.unwrap_or_else(|| panic!("{}: converts", test_case.description));
            (sql.len(), elapsed)
        });
        let [first, second, third] = test_case.depths;
        assert_eq!(
            (high - middle) * (second - first),
            (middle - low) * (third - second),
            "{}: each level must add the same SQL: {low}, {middle}, {high}",
            test_case.description
        );
        assert!(
            high_time <= low_time.max(TIMING_FLOOR) * test_case.expected_max_time_ratio,
            "{}: depth {third} took {high_time:?} against {low_time:?} at depth {first}",
            test_case.description
        );
    }
}

#[test]
#[ignore = "timing"]
fn given_large_literals_when_converting_then_time_stays_bounded() {
    let rows = |count: usize| vec!["(1)"; count].join(", ");
    let test_cases = [
        LargeLiteralTestCase {
            description: "an array literal of 250 elements converts",
            sql: format!("SELECT [{}] AS v", vec!["1"; 250].join(", ")),
            expected_converted: true,
            expected_budget_seconds: 15,
        },
        LargeLiteralTestCase {
            description: "VALUES of 1,000 rows converts",
            sql: format!("SELECT x FROM (VALUES {}) AS t(x)", rows(1000)),
            expected_converted: true,
            expected_budget_seconds: 15,
        },
        LargeLiteralTestCase {
            description: "4,000 unaliased DATE literals after a line comment, half one value, convert",
            sql: format!(
                "-- dates\nSELECT {}, {}",
                (1000..3000)
                    .map(|year| format!("DATE '{year}-01-01'"))
                    .collect::<Vec<String>>()
                    .join(", "),
                vec!["DATE '2024-01-01'"; 2000].join(", ")
            ),
            expected_converted: true,
            expected_budget_seconds: 15,
        },
        LargeLiteralTestCase {
            description: "VALUES of 100,000 rows refuses, not overflowing the stack",
            sql: format!("SELECT x FROM (VALUES {}) AS t(x)", rows(100_000)),
            expected_converted: false,
            expected_budget_seconds: 15,
        },
    ];
    for test_case in test_cases {
        let (converted, elapsed) = timed_conversion(&test_case.sql);
        assert_eq!(
            converted.is_some(),
            test_case.expected_converted,
            "{}",
            test_case.description
        );
        assert!(
            elapsed < Duration::from_secs(test_case.expected_budget_seconds),
            "{}: took {elapsed:?}",
            test_case.description
        );
    }
}

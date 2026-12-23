//! Databricks conversion of closed text readers into a result for each input text.

use sqlbabel_blocks::blocks::main::text_to_float::text_to_float;
use sqlbabel_blocks::blocks::main::text_to_number::text_to_number;
use sqlbabel_blocks::blocks::models::{NumberText, TextFailure};
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::MetricTestCase;

#[test]
fn given_closed_text_when_converting_strict_readers_then_map_each_text_to_its_result() {
    let number = |failure| {
        let target = SnowflakeType::Number {
            precision: 3,
            scale: 0,
        };
        let parse = text_to_number(
            "\"v\"",
            NumberText::Typed(target, failure),
            &ProvenanceLog::default(),
        )
        .expect("NUMBER(3,0) is a valid target");
        let parse = identify_raises(&parse).0;
        format!(
            "WITH t AS (SELECT ' 1.5' AS v UNION ALL SELECT '-2.5' UNION ALL SELECT 'e4' \
             UNION ALL SELECT '1234' UNION ALL SELECT 'abc') SELECT {parse} AS r FROM t"
        )
    };
    let float = |failure| {
        let parse = identify_raises(&text_to_float("\"v\"", failure, &ProvenanceLog::default())).0;
        format!(
            "WITH t AS (SELECT '0.1' AS v UNION ALL SELECT '-0' UNION ALL SELECT 'INF' \
             UNION ALL SELECT '-nan' UNION ALL SELECT 'x') SELECT {parse} AS r FROM t"
        )
    };
    let (strict, strict_float) = (number(TextFailure::Text), float(TextFailure::Text));
    let test_cases = [
        MetricTestCase {
            description: "a half rounds away from zero after trimming whitespace",
            setup: None,
            query: strict.clone(),
            expected_sql: Some("WHEN `v` = ' 1.5' THEN CAST('2' AS DECIMAL(3,0))"),
        },
        MetricTestCase {
            description: "a negative half rounds away from zero",
            setup: None,
            query: strict.clone(),
            expected_sql: Some("WHEN `v` = '-2.5' THEN CAST('-3' AS DECIMAL(3,0))"),
        },
        MetricTestCase {
            description: "an exponent without a mantissa reads as zero",
            setup: None,
            query: strict.clone(),
            expected_sql: Some("WHEN `v` = 'e4' THEN CAST('0' AS DECIMAL(3,0))"),
        },
        MetricTestCase {
            description: "a strict reader raises its own overflow error",
            setup: None,
            query: strict.clone(),
            expected_sql: Some("WHEN `v` = '1234' THEN CAST(RAISE_ERROR('sqlbabel:100039#"),
        },
        MetricTestCase {
            description: "a strict reader raises its own unread-text error",
            setup: None,
            query: strict.clone(),
            expected_sql: Some("WHEN `v` = 'abc' THEN CAST(RAISE_ERROR('sqlbabel:100038#"),
        },
        MetricTestCase {
            description: "a double keeps its shortest spelling",
            setup: None,
            query: strict_float.clone(),
            expected_sql: Some("WHEN `v` = '0.1' THEN CAST('0.1' AS DOUBLE)"),
        },
        MetricTestCase {
            description: "a negative zero double keeps its sign",
            setup: None,
            query: strict_float.clone(),
            expected_sql: Some("WHEN `v` = '-0' THEN CAST('-0.0' AS DOUBLE)"),
        },
        MetricTestCase {
            description: "infinity keeps its special value",
            setup: None,
            query: strict_float.clone(),
            expected_sql: Some("WHEN `v` = 'INF' THEN CAST('Infinity' AS DOUBLE)"),
        },
        MetricTestCase {
            description: "a signed NaN reads as NaN",
            setup: None,
            query: strict_float.clone(),
            expected_sql: Some("WHEN `v` = '-nan' THEN CAST('NaN' AS DOUBLE)"),
        },
        MetricTestCase {
            description: "a strict float reader raises for unread text",
            setup: None,
            query: strict_float.clone(),
            expected_sql: Some("WHEN `v` = 'x' THEN CAST(RAISE_ERROR('sqlbabel:100038#"),
        },
        MetricTestCase {
            description: "a tolerant float reader yields null for unread text",
            setup: None,
            query: float(TextFailure::Null),
            expected_sql: Some("WHEN `v` = 'x' THEN CAST(NULL AS DOUBLE)"),
        },
        MetricTestCase {
            description: "an exponent changes the digits the reader checks",
            setup: None,
            query: strict.replace("'abc'", "'1e1'"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "Snowflake reads hexadecimal text that the reader leaves unread",
            setup: None,
            query: float(TextFailure::Null).replace("'x'", "' -0X1f'"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let result = analyze_databricks(&test_case.query);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|c| c.sql.contains(test_case.expected_sql.unwrap_or_default())),
            test_case.expected_sql.map(|_| true),
            "{}: {result:?}",
            test_case.description
        );
    }
}

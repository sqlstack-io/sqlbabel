//! Databricks conversion of the reader's IPADDRESS formulas over closed literals.

use sqlbabel_blocks::addresses::main::address::address;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::MetricTestCase;

#[test]
fn given_address_literals_when_converting_then_databricks_reads_the_readers_text() {
    let query = |text: &str, prefix: Option<u8>, trying: bool| {
        let k = prefix.map_or("NULL".to_owned(), |p| p.to_string());
        let read = address(
            r#""INPUT"."V""#,
            prefix.map(|_| r#""INPUT"."K""#),
            trying,
            false,
        );
        identify_raises(&format!(
            r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '{text}' AS "V", CAST({k} AS DECIMAL(38,0)) AS "K") SELECT {read} AS "R" FROM "INPUT""#
        ))
        .0
    };
    let test_cases = [
        MetricTestCase {
            description: "IPv4-mapped text stays in hexadecimal words",
            setup: None,
            query: query("::FFFF:a0b:c0d", None, false),
            expected_sql: Some("WHEN '::FFFF:a0b:c0d' THEN '::ffff:a0b:c0d'"),
        },
        MetricTestCase {
            description: "only the first of two equal zero runs is compressed",
            setup: None,
            query: query("1:0:0:2:0:0:3:4", None, false),
            expected_sql: Some("THEN '1::2:0:0:3:4'"),
        },
        MetricTestCase {
            description: "truncation masks the bits past the prefix",
            setup: None,
            query: query("192.168.1.200", Some(13), false),
            expected_sql: Some("WHEN 13 THEN CASE WHEN `V` IS NULL"),
        },
        MetricTestCase {
            description: "truncated IPv4 text keeps the masked octets",
            setup: None,
            query: query("192.168.1.200", Some(13), false),
            expected_sql: Some("THEN '192.168.0.0'"),
        },
        MetricTestCase {
            description: "an IPv6 prefix past 128 raises the reader's range error",
            setup: None,
            query: query("2001:db8::1", Some(129), false),
            expected_sql: Some("CAST(RAISE_ERROR('sqlbabel:937#"),
        },
        MetricTestCase {
            description: "the TRY form reads text that is no address as NULL",
            setup: None,
            query: query("localhost", None, true),
            expected_sql: Some("WHEN 'localhost' THEN CAST(NULL AS STRING)"),
        },
    ];
    for test_case in test_cases {
        let program = format!("{}{}", test_case.setup.unwrap_or_default(), test_case.query);
        let actual = analyze_databricks(&program).ok().map(|result| result.sql);
        assert_eq!(
            actual.as_deref().map(|sql| test_case
                .expected_sql
                .is_some_and(|expected| sql.contains(expected))),
            test_case.expected_sql.map(|_| true),
            "{}: {:?}",
            test_case.description,
            actual
        );
    }
}

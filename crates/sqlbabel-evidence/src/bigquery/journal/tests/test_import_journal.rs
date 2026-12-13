//! BigQuery journal lines imported as results: rows and statement errors record, anything billed or answering the environment does not.

use serde_json::json;

use crate::bigquery::journal::_helpers::outcomes::imported as import_answer;
use crate::bigquery::journal::tests::helpers::{answered, imported};
use crate::bigquery::journal::tests::test_types::{ImportCounts, ImportTestCase};
use crate::results::models::ClockReadings;

#[test]
fn given_a_bigquery_journal_line_when_imported_then_only_unbilled_answers_to_the_sql_record() {
    let rows = || {
        json!({
            "state": "SUCCEEDED",
            "columns": [{ "name": "r", "type": "INT64" }],
            "rows": [["43"], [null]],
            "row_count": 2,
        })
    };
    let test_cases = [
        ImportTestCase {
            description: "rows answering the case's SQL record",
            line: answered(rows()),
            other_sql: None,
            expected_counts: ImportCounts {
                rows: 1,
                errors: 0,
                not_recordable: 0,
                unmatched: 0,
            },
        },
        ImportTestCase {
            description: "a statement error records",
            line: answered(json!({
                "state": "FAILED",
                "error": { "reason": "invalidQuery", "message": "Integer Overflow" },
            })),
            other_sql: None,
            expected_counts: ImportCounts {
                rows: 0,
                errors: 1,
                not_recordable: 0,
                unmatched: 0,
            },
        },
        ImportTestCase {
            description: "an error answering the environment records nothing",
            line: answered(json!({
                "state": "FAILED",
                "error": { "reason": "quotaExceeded", "message": "Quota exceeded" },
            })),
            other_sql: None,
            expected_counts: ImportCounts {
                rows: 0,
                errors: 0,
                not_recordable: 1,
                unmatched: 0,
            },
        },
        ImportTestCase {
            description: "rows from a job that billed bytes record nothing",
            line: {
                let mut line = answered(rows());
                line["bytes_billed"] = json!(10_485_760);
                line
            },
            other_sql: None,
            expected_counts: ImportCounts {
                rows: 0,
                errors: 0,
                not_recordable: 1,
                unmatched: 0,
            },
        },
        ImportTestCase {
            description: "rows whose cells do not read as their type record nothing",
            line: {
                let mut line = answered(rows());
                line["rows"] = json!([["43.5"], [null]]);
                line
            },
            other_sql: None,
            expected_counts: ImportCounts {
                rows: 0,
                errors: 0,
                not_recordable: 1,
                unmatched: 0,
            },
        },
        ImportTestCase {
            description: "a line whose job ID hash is not a SHA-256 records nothing",
            line: answered(json!({
                "state": "FAILED",
                "error": { "reason": "invalidQuery", "message": "Integer Overflow" },
                "job_id_sha256": "AB",
            })),
            other_sql: None,
            expected_counts: ImportCounts {
                rows: 0,
                errors: 0,
                not_recordable: 1,
                unmatched: 0,
            },
        },
        ImportTestCase {
            description: "a line no pending case's SQL matches is unmatched",
            line: answered(rows()),
            other_sql: Some("SELECT 1"),
            expected_counts: ImportCounts {
                rows: 0,
                errors: 0,
                not_recordable: 0,
                unmatched: 1,
            },
        },
    ];
    for test_case in &test_cases {
        assert_eq!(
            imported(test_case),
            test_case.expected_counts,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_clock_readings_when_imported_then_only_ordered_bounds_on_clock_cases_record() {
    let pending = |clock: bool| {
        serde_json::from_value(json!({
            "format": 1, "case_hash": "h", "case_reference": "now.toml#h001",
            "source_dialect": "bigquery", "session_parameters": {},
            "source_sql": "SELECT CURRENT_TIME() AS t, 1 AS i", "duckdb_version": "v2.0.0",
            "clock": clock.then_some("statement"),
        }))
        .expect("pending case")
    };
    let answer = |bounds: Option<(i64, i64)>| {
        serde_json::from_value(answered(json!({
            "sql_sha256": "s", "state": "SUCCEEDED",
            "columns": [{"name":"t", "type":"TIME"}, {"name":"i", "type":"INT64"}],
            "rows": [["00:00:00.000011", "1"]], "row_count": 1,
            "clock": bounds.map(|(a,b)| json!({"before_micros":a, "after_micros":b})),
        })))
        .expect("journal row")
    };
    let ordered = answer(Some((10, 12)));
    let case = pending(true);
    let result = import_answer((&case, &ordered), "BigQuery").expect("clock result");
    assert_eq!(
        result.metadata.clock,
        Some(ClockReadings {
            before_micros: 10,
            after_micros: 12,
            precisions: vec![Some(6), None],
        })
    );
    assert!(import_answer((&case, &answer(None)), "BigQuery").is_err());
    assert!(import_answer((&case, &answer(Some((12, 10)))), "BigQuery").is_err());
    assert!(import_answer((&pending(false), &ordered), "BigQuery").is_err());
}

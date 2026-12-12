//! BigQuery journal lines imported as results: rows and statement errors record, anything billed or answering the environment does not.

use serde_json::json;

use crate::bigquery::journal::tests::helpers::{answered, imported};
use crate::bigquery::journal::tests::test_types::{ImportCounts, ImportTestCase};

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

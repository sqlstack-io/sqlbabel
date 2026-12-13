//! BigQuery journal lines imported as results: rows and statement errors record, anything billed or answering the environment does not.

use serde_json::json;

use crate::bigquery::journal::_helpers::outcomes::imported as import_answer;
use crate::bigquery::journal::main::import_bigquery_journal::import_bigquery_journal;
use crate::bigquery::journal::tests::helpers::{answered, imported};
use crate::bigquery::journal::tests::test_types::{
    ClockImportTestCase, ConnectorTestCase, ImportCounts, ImportTestCase,
};
use crate::results::main::content_sha256::content_sha256;
use crate::results::models::ClockReadings;

#[test]
fn given_no_cache_setting_when_importing_then_the_connector_reports_only_known_facts() {
    let test_cases = [
        ConnectorTestCase {
            description: "query without a default dataset",
            sql: "SELECT 1 AS n",
            effect: json!(null),
            answer: json!({"columns":[{"name":"n","type":"INT64"}],"rows":[["1"]],"row_count":1}),
            expected_connector: "BigQuery jobs API, JSON cells, no dataset, maximumBytesBilled 0",
        },
        ConnectorTestCase {
            description: "effect in a scratch dataset",
            sql: "CREATE TABLE items (n INT64)",
            effect: json!({"statements":["CREATE TABLE items (n INT64)"],"probes":[],"parts":{
                "statements_sha256":"s","setup_sha256":"u","state_sha256":"t","parameters_sha256":"p"
            }}),
            answer: json!({"effect":{"case_hash":"h","before":[],"after":[],"statements":[
                {"command":"CREATE_TABLE","state":"SUCCEEDED","bytes_billed":0}
            ]}}),
            expected_connector: "BigQuery jobs API, JSON cells, a scratch default dataset, maximumBytesBilled 10485760 for each table a statement or probe may read",
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let results = root.join("results");
        let journal = root.join("journal.jsonl");
        let mut line = answered(test_case.answer);
        line["state"] = json!("SUCCEEDED");
        line["sql_sha256"] = json!(content_sha256(test_case.sql.as_bytes()));
        let pending = json!({
            "format":1,"case_hash":"h","case_reference":line["key"],"source_dialect":"bigquery",
            "session_parameters":{},"source_sql":test_case.sql,"duckdb_version":"v2.0.0","effect":test_case.effect
        });
        std::fs::write(root.join("h.json"), pending.to_string()).expect("pending case");
        std::fs::write(&journal, line.to_string()).expect("answer");
        import_bigquery_journal(&[journal], (root, &results), "BigQuery").expect("import");
        let metadata: serde_json::Value =
            serde_json::from_slice(&std::fs::read(results.join("h.json")).expect("result"))
                .expect("metadata");
        assert_eq!(
            metadata["connector"], test_case.expected_connector,
            "{}",
            test_case.description
        );
    }
}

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
    let test_cases = [
        ClockImportTestCase {
            description: "ordered clock bounds",
            clock: true,
            bounds: Some((10, 12)),
            expected_clock: Some(ClockReadings {
                before_micros: 10,
                after_micros: 12,
                precisions: vec![Some(6), None],
            }),
        },
        ClockImportTestCase {
            description: "missing bounds",
            clock: true,
            bounds: None,
            expected_clock: None,
        },
        ClockImportTestCase {
            description: "reversed bounds",
            clock: true,
            bounds: Some((12, 10)),
            expected_clock: None,
        },
        ClockImportTestCase {
            description: "unexpected bounds",
            clock: false,
            bounds: Some((10, 12)),
            expected_clock: None,
        },
    ];
    for test_case in test_cases {
        let result = import_answer(
            (&pending(test_case.clock), &answer(test_case.bounds)),
            "BigQuery",
        );
        assert_eq!(
            result.is_ok(),
            test_case.expected_clock.is_some(),
            "{}",
            test_case.description
        );
        assert_eq!(
            result.ok().and_then(|recorded| recorded.metadata.clock),
            test_case.expected_clock,
            "{}",
            test_case.description
        );
    }
}

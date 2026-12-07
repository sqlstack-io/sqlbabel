//! BigQuery journal lines imported as results: rows and statement errors record, anything billed or answering the environment does not.

use std::path::Path;

use serde_json::json;
use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::bigquery::journal::main::import_bigquery_journal::import_bigquery_journal;
use crate::bigquery::journal::tests::test_types::{ImportCounts, ImportTestCase};
use crate::cases::main::load_cases::load_cases;
use crate::pending::main::write_pending::write_pending;
use crate::results::main::content_sha256::content_sha256;

const CASE_FILE: &str = r#"
category = "translation"
construct = "bq.test.form"
session_profile = "bigquery-default-v1"

[[case]]
id = "t001"
description = "An INT64 plus one."
columns = [{ name = "x1", type = "INT64" }]
rows = [["42"], ["NULL"]]
query = "SELECT x1 + 1 AS r FROM input ORDER BY ordinal"
order = "ordered"
tags = ["type-combination"]
"#;

fn answered(fields: serde_json::Value) -> serde_json::Value {
    let mut line = json!({
        "key": "translation/math/form.toml#t001",
        "recorded_at": "2026-12-07T00:00:00Z",
        "bytes_billed": 0,
    });
    if let (Some(line), Some(fields)) = (line.as_object_mut(), fields.as_object()) {
        line.extend(fields.clone());
    }
    line
}

fn imported(test_case: &ImportTestCase) -> ImportCounts {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases_dir = root.join("cases").join("translation").join("math");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    std::fs::write(cases_dir.join("form.toml"), CASE_FILE).expect("case file");
    let policy_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-bigquery.toml");
    let policy = load_policy(&policy_path).expect("the BigQuery policy is valid");
    let cases = load_cases(&root.join("cases"), &policy).expect("cases load");
    let (results, pending) = (root.join("results"), root.join("pending"));
    std::fs::create_dir_all(&results).expect("results directory");
    write_pending(&cases, &results, &pending, "v2.0.0").expect("pending written");
    let sql = match test_case.answers_case {
        true => cases[0].source_sql.clone(),
        false => "SELECT 1".to_owned(),
    };
    let mut line = test_case.line.clone();
    line["sql_sha256"] = json!(content_sha256(sql.as_bytes()));
    let journal = root.join("journal.jsonl");
    std::fs::write(&journal, format!("{line}\n")).expect("journal");
    let summary = import_bigquery_journal(&[journal], (&pending, &results), "BigQuery")
        .expect("the journal imports");
    ImportCounts {
        rows: summary.rows,
        errors: summary.errors,
        not_recordable: summary.not_recordable.len(),
        unmatched: summary.unmatched,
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
            answers_case: true,
            expected: ImportCounts {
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
            answers_case: true,
            expected: ImportCounts {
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
            answers_case: true,
            expected: ImportCounts {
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
            answers_case: true,
            expected: ImportCounts {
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
            answers_case: true,
            expected: ImportCounts {
                rows: 0,
                errors: 0,
                not_recordable: 1,
                unmatched: 0,
            },
        },
        ImportTestCase {
            description: "a line no pending case's SQL matches is unmatched",
            line: answered(rows()),
            answers_case: false,
            expected: ImportCounts {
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
            test_case.expected,
            "{}",
            test_case.description
        );
    }
}

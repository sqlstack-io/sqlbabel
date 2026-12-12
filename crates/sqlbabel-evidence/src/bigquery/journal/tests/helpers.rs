//! Shared steps of the BigQuery journal import tests.

use std::path::Path;

use serde_json::json;
use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::bigquery::journal::main::import_bigquery_journal::import_bigquery_journal;
use crate::bigquery::journal::tests::test_types::{ImportCounts, ImportTestCase};
use crate::cases::main::load_cases::load_cases;
use crate::pending::main::write_pending::write_pending;
use crate::results::main::content_sha256::content_sha256;

/// The one case file every test imports a line against.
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

/// A journal line answering the case file's one case, with `fields` added.
pub(crate) fn answered(fields: serde_json::Value) -> serde_json::Value {
    let mut line = json!({
        "key": "translation/math/form.toml#t001",
        "job_id_sha256": content_sha256(b"job-1"),
        "recorded_at": "2026-12-07T00:00:00Z",
        "bytes_billed": 0,
    });
    for (key, value) in fields.as_object().into_iter().flatten() {
        line[key] = value.clone();
    }
    line
}

/// What importing the test case's line against the case file writes.
pub(crate) fn imported(test_case: &ImportTestCase) -> ImportCounts {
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
    let sql = test_case
        .other_sql
        .map_or_else(|| cases[0].source_sql.clone(), str::to_owned);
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

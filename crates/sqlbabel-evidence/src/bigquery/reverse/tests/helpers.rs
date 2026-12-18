//! Shared steps of the reverse verify tests: one DuckDB case, a stand-in conversion, a BigQuery journal answering it, then verify.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::json;
use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::bigquery::journal::main::import_bigquery_journal::import_bigquery_journal;
use crate::bigquery::profile::main::bigquery_evidence::bigquery_evidence;
use crate::bigquery::reverse::tests::test_types::{FixedConversion, FixedEffect};
use crate::cases::main::load_cases::load_cases;
use crate::pending::models::PendingCase;
use crate::results::main::content_sha256::content_sha256;
use crate::reverse::main::verify_reverse_cases::verify_reverse_cases;
use crate::reverse::main::write_reverse_pending::write_reverse_pending;
use crate::verify::models::{CaseVerdict, Verdict, VerifyInputs};

/// One DuckDB case reading BIGINT `x1`, its query as given, expecting `expected` when set.
fn case_file(query: &str, expected: Option<&str>) -> String {
    let expected = expected
        .map(|id| format!("expected_divergence = \"{id}\"\n"))
        .unwrap_or_default();
    format!(
        r#"
category = "translation"
construct = "dd.test.form"
session_profile = "bigquery-default-v1"

[[case]]
id = "t001"
description = "A BIGINT plus a constant."
columns = [{{ name = "x1", type = "BIGINT" }}]
rows = [["42"], ["NULL"]]
query = "{query}"
order = "ordered"
tags = ["type-combination"]
{expected}"#
    )
}

/// The verdict of the one case whose source is `query`, expecting `expected`: its conversion's pending file answered by `answer`, if any, then verified under the conversion `verified`.
pub(crate) fn reverse_verdict(
    (query, expected): (&str, Option<&str>),
    (recorded, answer): (&FixedConversion, Option<serde_json::Value>),
    verified: &FixedConversion,
) -> (CaseVerdict, Vec<String>, PendingCase) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases_dir = root.join("cases").join("translation");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    std::fs::write(cases_dir.join("form.toml"), case_file(query, expected)).expect("case file");
    let policy_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-duckdb.toml");
    let policy = load_policy(&policy_path).expect("the DuckDB policy is valid");
    let cases = load_cases(&root.join("cases"), &policy).expect("cases load");
    let (results, pending) = (root.join("results"), root.join("pending"));
    std::fs::create_dir_all(&results).expect("results directory");
    write_reverse_pending(
        &cases,
        (bigquery_evidence(), recorded),
        (&results, &pending),
        "v2.0.0",
    )
    .expect("pending written");
    let pending_case = only_pending(&pending);
    answer.into_iter().for_each(|mut line| {
        line["key"] = json!(pending_case.case_reference);
        line["recorded_at"] = json!("2026-12-08T00:00:00Z");
        line["job_id_sha256"] = json!(content_sha256(b"job-1"));
        line["bytes_billed"] = json!(0);
        line["sql_sha256"] = json!(content_sha256(pending_case.source_sql.as_bytes()));
        let journal = root.join("journal.jsonl");
        std::fs::write(&journal, format!("{line}\n")).expect("journal");
        import_bigquery_journal(&[journal], (&pending, &results), "BigQuery")
            .expect("the journal imports");
    });
    let report = verify_reverse_cases(
        bigquery_evidence(),
        VerifyInputs {
            cases: &cases,
            results: &results,
            policy: &policy,
            converter: verified,
            claims: &[],
            failure_modes: &BTreeMap::new(),
            audit_results: None,
            session_defaults: None,
            replay_cache: None,
        },
    )
    .expect("verify runs");
    let verdict = report.cases.into_iter().next().expect("one verdict");
    (verdict, report.unreferenced_results, pending_case)
}

fn only_pending(pending: &Path) -> PendingCase {
    let path = std::fs::read_dir(pending)
        .expect("pending directory")
        .flatten()
        .next()
        .expect("one pending file")
        .path();
    let text = std::fs::read_to_string(path).expect("pending file");
    serde_json::from_str(&text).expect("a pending case")
}

/// BigQuery's journal fields for a two-row INT64 result whose first value is `first`.
pub(crate) fn rows(first: &str) -> serde_json::Value {
    json!({
        "state": "SUCCEEDED",
        "columns": [{ "name": "r", "type": "INT64" }],
        "rows": [[first], [null]],
        "row_count": 2,
    })
}

/// BigQuery's journal fields for one row holding `values` in INT64 columns `r`, then `c`.
pub(crate) fn picked(values: &[Option<&str>]) -> serde_json::Value {
    let columns: Vec<serde_json::Value> = ["r", "c"]
        .iter()
        .take(values.len())
        .map(|name| json!({ "name": name, "type": "INT64" }))
        .collect();
    json!({ "state": "SUCCEEDED", "columns": columns, "rows": [values], "row_count": 1 })
}

/// BigQuery's journal fields for a statement that raised `message`.
pub(crate) fn raised(message: &str) -> serde_json::Value {
    json!({ "state": "FAILED", "error": { "reason": "invalidQuery", "message": message } })
}

/// The name of a verdict's kind in lower case, such as `passed` or `diverged`.
pub(crate) fn tag(verdict: &Verdict) -> String {
    format!("{verdict:?}")
        .split([' ', '{', '('])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// One DuckDB effect case deleting one of two rows of BIGINT table `t`, then reading `t`.
const EFFECT_CASE: &str = r#"
category = "effect"
construct = "dd.test.effect"
session_profile = "bigquery-default-v1"

[[case]]
id = "e001"
description = "DELETE one of two rows."
columns = []
rows = []
setup = ["CREATE TABLE t (a BIGINT)", "INSERT INTO t VALUES (1), (2)"]
tags = ["effect"]

[case.effect]
statements = ["DELETE FROM t WHERE a = 1"]
state = [{ table = "t" }]
"#;

/// BigQuery's journal fields for one probe reading of INT64 column `a`.
fn reading(values: &[&str]) -> serde_json::Value {
    let rows: Vec<serde_json::Value> = values.iter().map(|value| json!([value])).collect();
    json!({
        "columns": [{ "name": "a", "type": "INT64" }],
        "rows": rows,
        "row_count": values.len(),
        "bytes_billed": 0,
    })
}

/// BigQuery's journal fields for the effect case: the statement's outcome, then table `t` before and after.
pub(crate) fn effect_answer(
    statement: serde_json::Value,
    before: &[&str],
    after: &[&str],
) -> serde_json::Value {
    json!({
        "state": "SUCCEEDED",
        "bytes_billed": 20_971_520,
        "effect": {
            "statements": [statement],
            "before": [reading(before)],
            "after": [reading(after)],
        },
    })
}

/// BigQuery's outcome of a DELETE that removed `rows` rows, billed `billed` bytes and read `tables` tables.
pub(crate) fn deleted(rows: u64, (billed, tables): (u64, u64)) -> serde_json::Value {
    json!({ "state": "SUCCEEDED", "command": "DELETE", "affected_rows": rows, "bytes_billed": billed, "tables_read": tables })
}

/// The verdict tag of the effect case and the recordings no conversion names, its conversion `recorded` answered by `answer`, then verified under `verified`.
pub(crate) fn effect_verdict(
    recorded: &FixedEffect,
    answer: Option<serde_json::Value>,
    (verified, expects): (&FixedEffect, Option<&str>),
) -> (String, usize) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases_dir = root.join("cases").join("effect");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    let file = expects.map_or_else(
        || EFFECT_CASE.to_owned(),
        |id| {
            EFFECT_CASE.replacen(
                "id = \"e001\"\n",
                &format!("id = \"e001\"\nexpected_divergence = \"{id}\"\n"),
                1,
            )
        },
    );
    std::fs::write(cases_dir.join("form.toml"), file).expect("case file");
    let policy_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-duckdb.toml");
    let policy = load_policy(&policy_path).expect("the DuckDB policy is valid");
    let cases = load_cases(&root.join("cases"), &policy).expect("cases load");
    let (results, pending) = (root.join("results"), root.join("pending"));
    std::fs::create_dir_all(&results).expect("results directory");
    write_reverse_pending(
        &cases,
        (bigquery_evidence(), recorded),
        (&results, &pending),
        "v2.0.0",
    )
    .expect("pending written");
    let case = only_pending(&pending);
    answer.into_iter().for_each(|mut line| {
        line["key"] = json!(case.case_reference);
        line["recorded_at"] = json!("2026-12-10T00:00:00Z");
        line["job_id_sha256"] = json!(content_sha256(b"job-1"));
        line["sql_sha256"] = json!(content_sha256(case.source_sql.as_bytes()));
        line["effect"]["case_hash"] = json!(case.case_hash);
        let journal = root.join("journal.jsonl");
        std::fs::write(&journal, format!("{line}\n")).expect("journal");
        import_bigquery_journal(&[journal], (&pending, &results), "BigQuery")
            .expect("the journal imports");
    });
    let report = verify_reverse_cases(
        bigquery_evidence(),
        VerifyInputs {
            cases: &cases,
            results: &results,
            policy: &policy,
            converter: verified,
            claims: &[],
            failure_modes: &BTreeMap::new(),
            audit_results: None,
            session_defaults: None,
            replay_cache: None,
        },
    )
    .expect("verify runs");
    let verdict = report.cases.first().expect("one verdict");
    (tag(&verdict.verdict), report.unreferenced_results.len())
}

/// The script BigQuery records for `conversion`.
pub(crate) fn script(conversion: &FixedConversion) -> String {
    let setup: Vec<String> = conversion
        .setup
        .iter()
        .map(|sql| (*sql).to_owned())
        .collect();
    crate::bigquery::reverse::main::_recorded_script::recorded_script(&setup, conversion.sql)
}

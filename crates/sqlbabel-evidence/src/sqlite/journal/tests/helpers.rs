use std::path::Path;

use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::cases::main::load_cases::load_cases;
use crate::pending::main::write_pending::write_pending;
use crate::results::main::content_sha256::content_sha256;
use crate::sqlite::journal::main::import_sqlite_journal::import_sqlite_journal;
use crate::verify::main::verify_cases::verify_cases;
use crate::verify::models::VerifyInputs;
use crate::verify::types::{CaseConverter, FailureModes};

/// The header of a SQLite case file of one form, recorded in the repository's SQLite session profile.
const SQLITE_FORM: &str = r#"
category = "translation"
construct = "sl.test.form"
session_profile = "sqlite-default-v1"
"#;

/// Writes the `cases` blocks as one SQLite form, imports a journal answering each case `answers` names by id with its one cell, and verifies with `converter`: each case's verdict and its reason.
pub(crate) fn sqlite_round_trip(
    (cases, answers): (&[&str], &[(&str, Option<&str>)]),
    converter: &dyn CaseConverter,
) -> Vec<(String, String)> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases_dir = root.join("cases").join("translation");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    std::fs::write(
        cases_dir.join("form.toml"),
        format!("{SQLITE_FORM}{}", cases.concat()),
    )
    .expect("case file");
    let policy_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-sqlite.toml");
    let policy = load_policy(&policy_path).expect("the SQLite policy is valid");
    let cases = load_cases(&root.join("cases"), &policy).expect("cases load");
    let (results, pending) = (root.join("results"), root.join("pending"));
    std::fs::create_dir_all(&results).expect("results directory");
    write_pending(&cases, &results, &pending, "v2.0.0").expect("pending written");
    let journal: Vec<String> = answers
        .iter()
        .map(|(id, cell)| {
            let case = cases
                .iter()
                .find(|case| case.reference.ends_with(&format!("#{id}")))
                .expect("every answer names a case");
            serde_json::json!({
                "key": case.reference,
                "construct": case.construct,
                "sql_sha256": content_sha256(case.source_sql.as_bytes()),
                "recorded_at": "1970-01-01T00:00:00Z",
                "state": "SUCCEEDED",
                "columns": ["r"],
                "rows": [[cell]],
                "row_count": 1,
            })
            .to_string()
        })
        .collect();
    let journal_path = root.join("journal.jsonl");
    std::fs::write(&journal_path, journal.join("\n")).expect("journal written");
    let summary = import_sqlite_journal(&[journal_path], (&pending, &results), "3.54.1")
        .expect("the journal imports");
    assert_eq!(summary.rows, answers.len(), "every answer is recorded");
    let report = verify_cases(VerifyInputs {
        cases: &cases,
        results: &results,
        policy: &policy,
        converter,
        claims: &[],
        failure_modes: &FailureModes::new(),
        audit_results: None,
        session_defaults: None,
        replay_cache: None,
    })
    .expect("verify runs");
    report
        .cases
        .iter()
        .map(|case| {
            let verdict = serde_json::to_value(&case.verdict).expect("verdict serialises");
            let text = |key: &str| verdict[key].as_str().unwrap_or_default().to_owned();
            (text("verdict"), text("reason"))
        })
        .collect()
}

use std::path::Path;

use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::cases::main::effect_parts::effect_parts;
use crate::cases::main::load_cases::load_cases;
use crate::cases::models::LoadedCase;
use crate::errors::EvidenceError;
use crate::pending::main::write_pending::write_pending;
use crate::results::main::content_sha256::content_sha256;
use crate::results::main::load_receipt::load_receipt;
use crate::results::models::ResultMetadata;
use crate::sqlite::journal::main::import_sqlite_journal::import_sqlite_journal;
use crate::verify::main::verify_cases::verify_cases;
use crate::verify::models::VerifyInputs;
use crate::verify::types::{CaseConverter, FailureModes};

use crate::sqlite::journal::tests::test_types::BoundImport;

/// The header of a SQLite case file of one form, recorded in the repository's SQLite session profile.
const SQLITE_FORM: &str = r#"
category = "translation"
construct = "sl.test.form"
session_profile = "sqlite-default-v1"
"#;

/// Two effect cases running the same statement after different setups, so their SQL hashes alike.
const EFFECT_FORM: &str = r#"
category = "effect"
construct = "sl.dml.insert-stmt.values"
session_profile = "sqlite-default-v1"

[[case]]
id = "e001"
description = "an insert into an empty table"
columns = []
rows = []
setup = ["CREATE TABLE t (a INTEGER)"]
tags = ["effect"]

[case.effect]
statements = ["INSERT INTO t VALUES (1)"]
state = [{ table = "t" }]

[[case]]
id = "e002"
description = "the same insert into a table holding a row"
columns = []
rows = []
setup = ["CREATE TABLE t (a INTEGER)", "INSERT INTO t VALUES (0)"]
tags = ["effect"]

[case.effect]
statements = ["INSERT INTO t VALUES (1)"]
state = [{ table = "t" }]
"#;

/// Imports one journal line answering `e001` with `statement` as its statement's outcome, naming `e001`'s pending case hash when `own_hash` and `e002`'s otherwise: the effect receipts written, the cases left pending, whether `e002` got a result, and whether `e001`'s receipt reads back with its case's part hashes.
pub(crate) fn effect_import(statement: &str, own_hash: bool) -> (usize, usize, bool, bool) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases_dir = root.join("cases").join("translation").join("dml");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    std::fs::write(cases_dir.join("insert.toml"), EFFECT_FORM).expect("case file");
    let policy_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-sqlite.toml");
    let policy = load_policy(&policy_path).expect("the SQLite policy is valid");
    let cases = load_cases(&root.join("cases"), &policy).expect("cases load");
    let (results, pending) = (root.join("results"), root.join("pending"));
    std::fs::create_dir_all(&results).expect("results directory");
    write_pending(&cases, &results, &pending, "v2.0.0").expect("pending written");
    let [first, second] = cases.as_slice() else {
        panic!("the form holds two cases");
    };
    let statement: serde_json::Value = serde_json::from_str(statement).expect("statement JSON");
    let line = serde_json::json!({
        "key": first.reference,
        "construct": first.construct,
        "sql_sha256": content_sha256(first.source_sql.as_bytes()),
        "recorded_at": "1970-01-01T00:00:00Z",
        "state": "SUCCEEDED",
        "effect": {
            "case_hash": match own_hash {
                true => &first.hash,
                false => &second.hash,
            },
            "statements": [statement],
            "before": [{ "columns": ["a"], "rows": [], "row_count": 0 }],
            "after": [{ "columns": ["a"], "rows": [["integer:1"]], "row_count": 1 }],
        },
    });
    let journal = root.join("journal.jsonl");
    std::fs::write(&journal, line.to_string()).expect("journal written");
    let summary = import_sqlite_journal(&[journal], (&pending, &results), "3.54.1")
        .expect("the journal imports");
    let receipt = std::fs::read_to_string(results.join(format!("{}.json", first.hash)))
        .ok()
        .and_then(|text| serde_json::from_str::<ResultMetadata>(&text).ok())
        .and_then(|metadata| load_receipt(&results, &metadata).ok())
        .zip(effect_parts(first))
        .is_some_and(|(loaded, parts)| {
            loaded.receipt.statements_sha256 == parts.statements_sha256
                && loaded.receipt.setup_sha256 == parts.setup_sha256
                && loaded.receipt.state_sha256 == parts.state_sha256
                && loaded.receipt.parameters_sha256 == parts.parameters_sha256
                && loaded.probes.len() == 1
        });
    (
        summary.effects,
        summary.not_recordable.len(),
        results.join(format!("{}.json", second.hash)).exists(),
        receipt,
    )
}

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

/// One query case over one input row, binding `bindings`, a TOML inline array.
pub(crate) fn bound_case(id: &str, query: &str, bindings: &str) -> String {
    format!(
        "\n[[case]]\nid = \"{id}\"\ndescription = \"d\"\ncolumns = [{{ name = \"x1\", type = \"integer\" }}]\n\
         rows = [[\"1\"]]\nquery = \"{query}\"\norder = \"bag\"\nbinding = {bindings}\ntags = [\"type-combination\"]\n"
    )
}

/// The cases of a SQLite form file holding `cases`, loaded from a temporary directory it returns.
fn loaded_form(cases: &str) -> (tempfile::TempDir, Result<Vec<LoadedCase>, EvidenceError>) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let cases_dir = directory.path().join("cases").join("translation");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    std::fs::write(cases_dir.join("form.toml"), format!("{SQLITE_FORM}{cases}"))
        .expect("case file");
    let policy_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-sqlite.toml");
    let policy = load_policy(&policy_path).expect("the SQLite policy is valid");
    let cases = load_cases(&directory.path().join("cases"), &policy);
    (directory, cases)
}

/// The problems loading a form file holding `cases` reports; loading must fail.
pub(crate) fn binding_problems(cases: &str) -> Vec<String> {
    let (_directory, loaded) = loaded_form(cases);
    let Err(EvidenceError::InvalidCases(problems)) = loaded else {
        panic!("the cases load: {loaded:?}");
    };
    problems
}

/// Two cases running `query` bound to `first` and `second`, and a journal line answering the first with `integer:1`: how they compare and which receipts importing it writes.
pub(crate) fn bound_import(query: &str, (first, second): (&str, &str)) -> BoundImport {
    let (directory, cases) = loaded_form(&format!(
        "{}{}",
        bound_case("t001", query, first),
        bound_case("t002", query, second),
    ));
    let cases = cases.expect("cases load");
    let [answered, other] = cases.as_slice() else {
        panic!("the form holds two cases");
    };
    let root = directory.path();
    let (results, pending) = (root.join("results"), root.join("pending"));
    std::fs::create_dir_all(&results).expect("results directory");
    write_pending(&cases, &results, &pending, "v2.0.0").expect("pending written");
    let line = serde_json::json!({
        "key": answered.reference,
        "construct": answered.construct,
        "sql_sha256": content_sha256(answered.source_sql.as_bytes()),
        "recorded_at": "1970-01-01T00:00:00Z",
        "state": "SUCCEEDED",
        "columns": ["r"],
        "rows": [["integer:1"]],
        "row_count": 1,
        "bindings": [{ "marker": "?1", "value": "1" }],
    });
    let journal = root.join("journal.jsonl");
    std::fs::write(&journal, line.to_string()).expect("journal written");
    let summary = import_sqlite_journal(&[journal], (&pending, &results), "3.54.1")
        .expect("the journal imports");
    BoundImport {
        same_sql: answered.source_sql == other.source_sql,
        same_hash: answered.hash == other.hash,
        imported_rows: summary.rows,
        answered_recorded: results.join(format!("{}.json", answered.hash)).exists(),
        other_recorded: results.join(format!("{}.json", other.hash)).exists(),
    }
}

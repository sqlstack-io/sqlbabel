use std::path::Path;

use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::cases::main::load_cases::load_cases;
use crate::errors::EvidenceError;
use crate::pending::main::write_pending::write_pending;
use crate::results::main::content_sha256::content_sha256;
use crate::sqlite::journal::main::import_sqlite_journal::import_sqlite_journal;

const HEADER: &str = "category = \"translation\"\nconstruct = \"sl.test.form\"\nsession_profile = \"sqlite-default-v1\"\n";

/// One query case over one input row, binding `bindings`, a TOML inline array.
fn bound_case(id: &str, query: &str, bindings: &str) -> String {
    format!(
        "\n[[case]]\nid = \"{id}\"\ndescription = \"d\"\ncolumns = [{{ name = \"x1\", type = \"integer\" }}]\n\
         rows = [[\"1\"]]\nquery = \"{query}\"\norder = \"bag\"\nbinding = {bindings}\ntags = [\"type-combination\"]\n"
    )
}

fn loaded(
    cases: &str,
) -> (
    tempfile::TempDir,
    Result<Vec<crate::cases::models::LoadedCase>, EvidenceError>,
) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let cases_dir = directory.path().join("cases").join("translation");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    std::fs::write(cases_dir.join("form.toml"), format!("{HEADER}{cases}")).expect("case file");
    let policy_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-sqlite.toml");
    let policy = load_policy(&policy_path).expect("the SQLite policy is valid");
    let cases = load_cases(&directory.path().join("cases"), &policy);
    (directory, cases)
}

#[test]
fn given_two_cases_running_one_query_with_other_values_when_a_journal_answers_one_then_only_that_case_is_recorded()
 {
    let query = "SELECT ?1 AS r FROM input";
    let (directory, cases) = loaded(&format!(
        "{}{}",
        bound_case("t001", query, "[{ marker = \"?1\", value = \"1\" }]"),
        bound_case("t002", query, "[{ marker = \"?1\", value = \"'1'\" }]"),
    ));
    let cases = cases.expect("cases load");
    let [integer, text] = cases.as_slice() else {
        panic!("the form holds two cases");
    };
    assert_eq!(
        integer.source_sql, text.source_sql,
        "the two cases send the same SQL"
    );
    assert_ne!(
        integer.hash, text.hash,
        "the bound value is part of the case hash"
    );
    let root = directory.path();
    let (results, pending) = (root.join("results"), root.join("pending"));
    std::fs::create_dir_all(&results).expect("results directory");
    write_pending(&cases, &results, &pending, "v2.0.0").expect("pending written");
    let line = serde_json::json!({
        "key": integer.reference,
        "construct": integer.construct,
        "sql_sha256": content_sha256(integer.source_sql.as_bytes()),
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

    assert_eq!(summary.rows, 1);
    assert!(results.join(format!("{}.json", integer.hash)).exists());
    assert!(
        !results.join(format!("{}.json", text.hash)).exists(),
        "a line bound to 1 does not answer the case bound to '1'"
    );
}

#[test]
fn given_bindings_the_recorder_cannot_bind_when_cases_load_then_loading_fails_naming_the_case() {
    let test_cases = [
        (
            "a marker numbered 0",
            bound_case("t001", "SELECT ?1 AS r FROM input", "[{ marker = \"?0\", value = \"1\" }]"),
            "`?0` is no",
        ),
        (
            "a value that is no literal",
            bound_case("t001", "SELECT ?1 AS r FROM input", "[{ marker = \"?1\", value = \"abs(1)\" }]"),
            "is no single literal",
        ),
        (
            "one marker bound twice",
            bound_case(
                "t001",
                "SELECT ?1 AS r FROM input",
                "[{ marker = \"?1\", value = \"1\" }, { marker = \"?1\", value = \"2\" }]",
            ),
            "is bound twice",
        ),
        (
            "bindings on an expression case",
            "\n[[case]]\nid = \"t001\"\ndescription = \"d\"\ncolumns = [{ name = \"x1\", type = \"integer\" }]\n\
             rows = [[\"1\"]]\nexpression = \"?1\"\nbinding = [{ marker = \"?1\", value = \"1\" }]\ntags = [\"type-combination\"]\n"
                .to_owned(),
            "only a query case",
        ),
    ];
    for (description, case, expected) in test_cases {
        let (_directory, cases) = loaded(&case);
        match cases {
            Err(EvidenceError::InvalidCases(problems)) => {
                assert!(
                    problems
                        .iter()
                        .any(|problem| problem.contains("form.toml#t001")
                            && problem.contains(expected)),
                    "{description}: {problems:?}"
                )
            }
            other => panic!("{description}: {other:?}"),
        }
    }
}

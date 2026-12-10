use std::collections::BTreeSet;

use sqlbabel_convert::analysis::main::whole_statement::whole_statement;
use sqlbabel_parse::sqlite::parse::main::parse::parse as parse_sqlite;

use crate::statements::_helpers::sqlite_spellings::sqlite_tree_spellings;
use crate::statements::models::{Outcome, Statement};

/// A statement of `reference` with `outcome`, refused with `code` on `key` when either is given.
pub(crate) fn statement(reference: &str, outcome: Outcome, code: &str, key: &str) -> Statement {
    Statement {
        reference: reference.to_owned(),
        hash: String::new(),
        outcome,
        codes: [code]
            .into_iter()
            .filter(|code| !code.is_empty())
            .map(str::to_owned)
            .collect(),
        refused: [key]
            .into_iter()
            .filter(|key| !key.is_empty())
            .map(str::to_owned)
            .collect(),
        constructs: Vec::new(),
        microsecond_receipt: None,
        effect: None,
        calls: Vec::new(),
        rejection_siblings: Vec::new(),
        setup_constructs: Vec::new(),
        fixture_constructs: Vec::new(),
        refused_statement: None,
        column_types: Vec::new(),
        error_sqlstate: None,
        environment_fault: None,
    }
}

/// The tree spelling keys of the one SQLite statement `sql` holds, read whole.
pub(crate) fn sqlite_tree_keys(sql: &str) -> BTreeSet<String> {
    whole_statement(parse_sqlite(sql))
        .map(|statement| sqlite_tree_spellings(&statement))
        .unwrap_or_default()
}

/// The names the SQLite catalogue's forms of the page `source` call, sorted, each once.
pub(crate) fn aggregate_page_forms(source: &str) -> Vec<String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../coverage/syntax-sqlite/catalogue/functions.toml");
    let text = std::fs::read_to_string(&path).expect("the SQLite catalogue reads");
    let catalogue: toml::Value = toml::from_str(&text).expect("the SQLite catalogue parses");
    let names: BTreeSet<String> = catalogue
        .get("form")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|form| form.get("source").and_then(toml::Value::as_str) == Some(source))
        .filter_map(|form| form.get("grammar")?.get(0)?.as_str())
        .filter_map(|grammar| grammar.split('(').next())
        .map(|name| name.trim().to_ascii_uppercase())
        .collect();
    names.into_iter().collect()
}

/// The cast keys of each column type a one-case file reads, under the policy file `policy`, sorted.
pub(crate) fn cast_keys_of_columns(policy: &str, case_file: &str) -> Vec<Vec<String>> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = sqlbabel_policy::policy::main::load_policy::load_policy(
        &root.join("crates/sqlbabel-policy").join(policy),
    )
    .expect("the policy loads");
    let directory = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(directory.path().join("typed.toml"), case_file).expect("the case file writes");
    let cases = sqlbabel_evidence::cases::main::load_cases::load_cases(directory.path(), &policy)
        .expect("the case loads");
    let mut keys: Vec<Vec<String>> =
        crate::statements::_helpers::constructs::column_types(&cases[0])
            .into_iter()
            .map(|keys| {
                keys.into_iter()
                    .filter(|key| key.starts_with("cast:"))
                    .collect()
            })
            .collect();
    keys.sort();
    keys
}

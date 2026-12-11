use crate::duckdb::analysis::main::analyze_effect::analyze_effect;
use crate::duckdb::conversion::models::{ConvertedEffect, DuckdbOptions};

/// The setup every generated effect case starts with: a table `t` of an INTEGER and a VARCHAR column, and a table `u` beside it.
const SETUP: [&str; 4] = [
    "CREATE TABLE t (a INTEGER, b VARCHAR)",
    "INSERT INTO t VALUES (1, 'x'), (2, 'y'), (3, NULL)",
    "CREATE TABLE u (a INTEGER, c VARCHAR)",
    "INSERT INTO u VALUES (2, 'z'), (4, 'w')",
];

/// The effect case of `statements` after the generated setup, read back by `probes`, converted to BigQuery, or the reason it is refused.
pub(crate) fn converted(statements: &[&str], probes: &[&str]) -> Result<ConvertedEffect, String> {
    let owned =
        |items: &[&str]| -> Vec<String> { items.iter().map(|item| (*item).to_owned()).collect() };
    analyze_effect(
        (&owned(&SETUP), &owned(statements)),
        &owned(probes),
        DuckdbOptions::default(),
    )
    .map_err(|refusal| refusal.reason)
}

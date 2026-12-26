//! Read a closed setup and the query that consumes it as one DuckDB query, for any writer.

use crate::duckdb::analysis::_helpers::catalogue::catalogue_query;
use crate::duckdb::analysis::_helpers::in_memory::snapshot_query;

/// The query that reads an in-memory snapshot or a catalogue the setup builds, without running the setup.
pub fn closed_query(setup: &str, sql: &str) -> Option<String> {
    if setup.starts_with("ATTACH ")
        && let Some(query) = snapshot_query(setup, sql)
    {
        return Some(query);
    }
    catalogue_query(setup, sql)
}

/// The query reading one temporary table built from constant rows, with that table as its first common table expression.
pub fn inlined_query(setup: &str, sql: &str) -> Option<String> {
    let rest = setup.strip_prefix("CREATE TEMPORARY TABLE \"")?;
    let (name, body) = rest.split_once("\" AS ")?;
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        || !body.starts_with("SELECT ")
        || body.contains(';')
        || body
            .match_indices(" FROM ")
            .any(|(at, from)| !body[at + from.len()..].starts_with('('))
        || sql.contains(&format!("\"{name}\" AS ("))
    {
        return None;
    }
    let table = format!("\"{name}\" AS ({body})");
    if let Some(ctes) = sql.strip_prefix("WITH ") {
        return (!ctes.starts_with("RECURSIVE ")).then(|| format!("WITH {table}, {ctes}"));
    }
    sql.starts_with("SELECT ")
        .then(|| format!("WITH {table} {sql}"))
}

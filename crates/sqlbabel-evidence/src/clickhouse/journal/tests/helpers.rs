use std::path::Path;

use sqlbabel_compare::values::main::canonical_rows::canonical_rows;

use crate::clickhouse::journal::main::import_clickhouse_journal::import_clickhouse_journal;
use crate::clickhouse::journal::models::ImportSummary;
use crate::clickhouse::journal::tests::test_types::Import;
use crate::results::main::content_sha256::content_sha256;
use crate::results::main::load_result::load_result;

/// The pending case's source SQL; its SHA-256 names it in journals.
const SOURCE_SQL: &str = "SELECT 1 AS r";
/// Its case hash.
const CASE_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000001";

/// Imports the journal line of `fields` for the one pending ClickHouse case, into `root/results`.
fn import(root: &Path, fields: &serde_json::Value) -> ImportSummary {
    let pending = root.join("pending");
    std::fs::create_dir_all(&pending).expect("pending directory");
    let case = serde_json::json!({
        "format": 1,
        "case_hash": CASE_HASH,
        "case_reference": "translation/numbers/plus.toml#t001",
        "source_dialect": "clickhouse",
        "session_parameters": {},
        "pinned_parameters": {"timezone": "UTC"},
        "source_sql": SOURCE_SQL,
        "duckdb_version": "v2.0.0",
    });
    std::fs::write(pending.join(format!("{CASE_HASH}.json")), case.to_string())
        .expect("pending case written");
    let mut line = serde_json::json!({
        "key": "translation/numbers/plus.toml#t001",
        "construct": "ch.operators.plus",
        "sql_sha256": content_sha256(SOURCE_SQL.as_bytes()),
        "recorded_at": "2026-11-30T01:40:02Z",
    });
    line.as_object_mut().expect("the line is an object").extend(
        fields
            .as_object()
            .expect("the fields are an object")
            .clone(),
    );
    let journal = root.join("journal.jsonl");
    std::fs::write(&journal, line.to_string()).expect("journal written");
    import_clickhouse_journal(&[journal], (&pending, &root.join("results")), "26.1.12.23")
        .expect("the journal imports")
}

/// What importing the line of `fields` twice does; a pending reason holding `fragment` becomes it.
pub(crate) fn import_twice(fields: &serde_json::Value, fragment: Option<&str>) -> Import {
    let directory = tempfile::tempdir().expect("temporary directory");
    let first = import(directory.path(), fields);
    let second = import(directory.path(), fields);
    let stored = load_result(&directory.path().join("results"), CASE_HASH)
        .expect("a written result reads back");
    let errno = stored
        .as_ref()
        .and_then(|stored| stored.metadata.error.as_ref()?.errno);
    let read_back = stored.and_then(|stored| {
        let types = stored
            .metadata
            .columns
            .iter()
            .map(|column| column.type_name.clone())
            .collect();
        stored.rows.map(|rows| {
            (
                types,
                canonical_rows(&rows.rows).expect("decoded cells are canonical"),
            )
        })
    });
    Import {
        rows: first.rows,
        errors: first.errors,
        errno,
        read_back,
        pending_reason: first.not_recordable.first().map(|(_, reason)| {
            fragment
                .filter(|fragment| reason.contains(fragment))
                .map_or_else(|| reason.clone(), str::to_owned)
        }),
        already_recorded: second.already_recorded,
    }
}

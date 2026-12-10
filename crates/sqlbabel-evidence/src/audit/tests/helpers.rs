use std::path::Path;

use crate::audit::main::compare_audit::compare_audit;
use crate::audit::main::exempt_nondeterministic::exempt_nondeterministic;
use crate::audit::models::{AuditEntry, AuditOutcome};

/// The hash of the one case each test records.
pub(crate) const HASH: &str = "00325164574c7483e016fe8734294bdb4fec8449effb2c69e6c34c77a9b432ca";

/// The one case the exemption tests audit.
pub(crate) const REFERENCE: &str = "translation/functions/datetime.now.hand.toml#h001";

/// The outcome, then its reason and detail when it has them, joined by `: `.
fn rendered(outcome: &AuditOutcome) -> String {
    let value = serde_json::to_value(outcome).expect("the outcome serializes");
    ["outcome", "reason", "detail"]
        .iter()
        .filter_map(|key| value.get(key).and_then(serde_json::Value::as_str))
        .collect::<Vec<&str>>()
        .join(": ")
}

/// The audit's one entry, rendered, for a stored and a fresh recording `stored` and `fresh` write.
pub(crate) fn audited(stored: fn(&Path), fresh: fn(&Path)) -> Vec<String> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let (stored_dir, fresh_dir) = (
        directory.path().join("stored"),
        directory.path().join("fresh"),
    );
    std::fs::create_dir_all(&stored_dir).expect("stored directory");
    std::fs::create_dir_all(&fresh_dir).expect("fresh directory");
    stored(&stored_dir);
    fresh(&fresh_dir);
    compare_audit(&[], &stored_dir, &fresh_dir)
        .expect("the audit runs")
        .iter()
        .map(|entry| rendered(&entry.outcome))
        .collect()
}

/// The one audited case with `outcome`, rendered after exempting by `list`, or the error.
pub(crate) fn exempted(outcome: AuditOutcome, list: &str) -> Result<String, String> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().join("nondeterministic.toml");
    std::fs::write(&path, list).expect("list written");
    let entries = vec![AuditEntry {
        hash: "0".repeat(64),
        reference: Some(REFERENCE.to_owned()),
        stored_warehouse_version: None,
        fresh_warehouse_version: None,
        outcome,
    }];
    exempt_nondeterministic(entries, &path)
        .map(|entries| rendered(&entries[0].outcome))
        .map_err(|error| error.to_string())
}

pub(crate) fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).expect("file written");
}

/// A PostgreSQL error result raising `sqlstate`.
pub(crate) fn error_result(dir: &Path, sqlstate: &str) {
    write(
        dir,
        &format!("{HASH}.json"),
        &format!(
            r#"{{"format": 1, "case_hash": "{HASH}", "outcome": "error", "recorder": "test",
"connector": "test", "query_id_sha256": null, "warehouse_version": "18.6", "duckdb_version": "v2.0.0",
"recorded_at": "2026-12-10T00:00:00Z", "session_parameters": {{}}, "columns": [], "row_count": null,
"arrow_sha256": null, "error": {{"errno": null, "sqlstate": "{sqlstate}", "message": "m"}},
"source_dialect": "postgres"}}"#
        ),
    );
}

/// A PostgreSQL effect result whose one statement affected `rows` rows, with no probe.
pub(crate) fn effect_result(dir: &Path, rows: u64) {
    write(
        dir,
        &format!("{HASH}.json"),
        &format!(
            r#"{{"format": 1, "case_hash": "{HASH}", "outcome": "effect", "recorder": "test",
"connector": "test", "query_id_sha256": null, "warehouse_version": "18.6", "duckdb_version": "v2.0.0",
"recorded_at": "2026-12-10T00:00:00Z", "session_parameters": {{}}, "columns": [], "row_count": null,
"arrow_sha256": null, "error": null, "source_dialect": "postgres"}}"#
        ),
    );
    let sha = "0".repeat(64);
    write(
        dir,
        &format!("{HASH}.effect.json"),
        &format!(
            r#"{{"format": 1, "case_hash": "{HASH}", "statements_sha256": "{sha}", "setup_sha256": "{sha}",
"state_sha256": "{sha}", "parameters_sha256": "{sha}",
"outcomes": [{{"outcome": "done", "affected_rows": {rows}, "command": "UPDATE"}}], "probes": []}}"#
        ),
    );
}

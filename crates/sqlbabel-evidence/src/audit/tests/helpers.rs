use sqlbabel_policy::policy::models::EvidenceDialect;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ArrayRef, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::ipc::writer::FileWriter;
use arrow::record_batch::RecordBatch;

use crate::audit::main::compare_audit::compare_audit;
use crate::audit::main::exempt_nondeterministic::exempt_nondeterministic;
use crate::audit::models::AuditOutcome;
use crate::results::main::content_sha256::content_sha256;

/// BigQuery and its text type, whose probes read a table in no order.
pub(crate) const BIGQUERY_TEXT: (&str, &str) = ("bigquery", "STRING");

/// PostgreSQL and its text type, whose probes order a table's rows.
pub(crate) const POSTGRES_TEXT: (&str, &str) = ("postgres", "TEXT");

/// The hash of the one case each test records.
pub(crate) const HASH: &str = "00325164574c7483e016fe8734294bdb4fec8449effb2c69e6c34c77a9b432ca";

/// The listed case's result columns: its clock column `r` and a plain one.
const CLOCK_COLUMNS: &[(&str, &str)] = &[("r", "TIMESTAMPTZ"), ("x1", "INT4")];

/// The listed case's result with the clock at `clock` and `x1` holding `ones`.
pub(crate) fn clock_result(dir: &Path, clock: &str, ones: &[&str]) {
    let rows: Vec<[&str; 2]> = ones.iter().map(|one| [clock, *one]).collect();
    let cells: Vec<&[&str]> = rows.iter().map(|row| row.as_slice()).collect();
    rows_result(dir, CLOCK_COLUMNS, &cells);
}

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

/// The stored and fresh directories `stored` and `fresh` write, in a temporary directory.
fn recordings(stored: fn(&Path), fresh: fn(&Path)) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let (stored_dir, fresh_dir) = (
        directory.path().join("stored"),
        directory.path().join("fresh"),
    );
    std::fs::create_dir_all(&stored_dir).expect("stored directory");
    std::fs::create_dir_all(&fresh_dir).expect("fresh directory");
    stored(&stored_dir);
    fresh(&fresh_dir);
    (directory, stored_dir, fresh_dir)
}

/// The audit's one entry, rendered, for a stored and a fresh recording `stored` and `fresh` write.
pub(crate) fn audited(
    stored: fn(&Path),
    fresh: fn(&Path),
    unordered: &BTreeMap<String, EvidenceDialect>,
) -> Vec<String> {
    let (_directory, stored_dir, fresh_dir) = recordings(stored, fresh);
    compare_audit(&[], &stored_dir, &fresh_dir, unordered)
        .expect("the audit runs")
        .iter()
        .map(|entry| rendered(&entry.outcome))
        .collect()
}

/// The audit of [`REFERENCE`]'s recordings, rendered after exempting by `list`, or the error.
pub(crate) fn exempted(stored: fn(&Path), fresh: fn(&Path), list: &str) -> Result<String, String> {
    let (directory, stored_dir, fresh_dir) = recordings(stored, fresh);
    let path = directory.path().join("nondeterministic.toml");
    std::fs::write(&path, list).expect("list written");
    let mut entries =
        compare_audit(&[], &stored_dir, &fresh_dir, &BTreeMap::new()).expect("the audit runs");
    entries[0].reference = Some(REFERENCE.to_owned());
    exempt_nondeterministic(entries, &[], (&stored_dir, &fresh_dir), &path)
        .map(|entries| rendered(&entries[0].outcome))
        .map_err(|error| error.to_string())
}

/// A PostgreSQL rows result of text `cells`, one inner slice per row, under `columns` of (name, type).
pub(crate) fn rows_result(dir: &Path, columns: &[(&str, &str)], cells: &[&[&str]]) {
    let fields: Vec<Field> = columns
        .iter()
        .map(|(name, _)| Field::new(*name, DataType::Utf8, true))
        .collect();
    let schema = Arc::new(Schema::new(fields));
    let arrays: Vec<ArrayRef> = (0..columns.len())
        .map(|index| {
            Arc::new(StringArray::from(
                cells.iter().map(|row| Some(row[index])).collect::<Vec<_>>(),
            )) as ArrayRef
        })
        .collect();
    let batch = RecordBatch::try_new(Arc::clone(&schema), arrays).expect("batch");
    let arrow_path = dir.join(format!("{HASH}.arrow"));
    let mut writer = FileWriter::try_new(
        std::fs::File::create(&arrow_path).expect("arrow file"),
        &schema,
    )
    .expect("arrow writer");
    writer.write(&batch).expect("batch written");
    writer.finish().expect("arrow file finished");
    let sha = content_sha256(&std::fs::read(&arrow_path).expect("arrow file read"));
    let described: Vec<String> = columns
        .iter()
        .map(|(name, type_name)| {
            format!(
                r#"{{"name": "{name}", "type_code": null, "type_name": "{type_name}", "precision": null,
"scale": null, "internal_size": null, "nullable": null}}"#
            )
        })
        .collect();
    write(
        dir,
        &format!("{HASH}.json"),
        &format!(
            r#"{{"format": 1, "case_hash": "{HASH}", "outcome": "rows", "recorder": "test",
"connector": "test", "query_id_sha256": null, "warehouse_version": "18.6", "duckdb_version": "v2.0.0",
"recorded_at": "2026-12-10T00:00:00Z", "session_parameters": {{}}, "columns": [{}],
"row_count": {}, "arrow_sha256": "{sha}", "error": null, "source_dialect": "postgres"}}"#,
            described.join(", "),
            cells.len()
        ),
    );
}

pub(crate) fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).expect("file written");
}

/// A PostgreSQL error result raising `sqlstate`.
pub(crate) fn error_result(dir: &Path, sqlstate: &str) {
    identified_error_result(dir, (sqlstate, "null"));
}

/// A PostgreSQL error result raising `sqlstate`, whose query ID hash is `query_id` as JSON.
pub(crate) fn identified_error_result(dir: &Path, (sqlstate, query_id): (&str, &str)) {
    write(
        dir,
        &format!("{HASH}.json"),
        &format!(
            r#"{{"format": 1, "case_hash": "{HASH}", "outcome": "error", "recorder": "test",
"connector": "test", "query_id_sha256": {query_id}, "warehouse_version": "18.6", "duckdb_version": "v2.0.0",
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

/// An effect result recorded on `dialect`, whose one probe of text column `a`, of the dialect's type `type_name`, holds `cells` in this order both before and after its one statement.
pub(crate) fn probed_effect_result(dir: &Path, (dialect, type_name): (&str, &str), cells: &[&str]) {
    write(
        dir,
        &format!("{HASH}.json"),
        &format!(
            r#"{{"format": 1, "case_hash": "{HASH}", "outcome": "effect", "recorder": "test",
"connector": "test", "query_id_sha256": null, "warehouse_version": "test", "duckdb_version": "v2.0.0",
"recorded_at": "2026-12-10T00:00:00Z", "session_parameters": {{}}, "columns": [], "row_count": null,
"arrow_sha256": null, "error": null, "source_dialect": "{dialect}"}}"#
        ),
    );
    let schema = Arc::new(Schema::new(vec![Field::new("a", DataType::Utf8, true)]));
    let column: ArrayRef = Arc::new(StringArray::from(
        cells.iter().map(|cell| Some(*cell)).collect::<Vec<_>>(),
    ));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![column]).expect("batch");
    let mut shas: Vec<String> = Vec::new();
    for phase in ["before", "after"] {
        let path = dir.join(format!("{HASH}.p0.{phase}.arrow"));
        let mut writer =
            FileWriter::try_new(std::fs::File::create(&path).expect("arrow file"), &schema)
                .expect("arrow writer");
        writer.write(&batch).expect("batch written");
        writer.finish().expect("arrow file finished");
        shas.push(content_sha256(
            &std::fs::read(&path).expect("arrow file read"),
        ));
    }
    let sha = "0".repeat(64);
    let rows = |arrow_sha: &str| {
        format!(
            r#"{{"columns": [{{"name": "a", "type_code": null, "type_name": "{type_name}", "precision": null,
"scale": null, "internal_size": null, "nullable": null}}], "row_count": {}, "arrow_sha256": "{arrow_sha}"}}"#,
            cells.len()
        )
    };
    write(
        dir,
        &format!("{HASH}.effect.json"),
        &format!(
            r#"{{"format": 1, "case_hash": "{HASH}", "statements_sha256": "{sha}", "setup_sha256": "{sha}",
"state_sha256": "{sha}", "parameters_sha256": "{sha}",
"outcomes": [{{"outcome": "done", "command": "INSERT"}}],
"probes": [{{"before": {}, "after": {}}}]}}"#,
            rows(&shas[0]),
            rows(&shas[1])
        ),
    );
}

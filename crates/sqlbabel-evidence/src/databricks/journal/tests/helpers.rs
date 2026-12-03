use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use sqlbabel_compare::values::main::canonical_rows::canonical_rows;
use sqlbabel_compare::values::models::CanonicalValue;

use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::cases::main::effect_parts::effect_parts;
use crate::cases::main::load_cases::load_cases;
use crate::constants::MICROSECOND_RESULTS_DIR;
use crate::databricks::journal::main::import_databricks_journal::import_databricks_journal;
use crate::databricks::journal::models::ImportSummary;
use crate::databricks::journal::tests::test_types::{
    MicrosecondRead, Outcome, Refusal, ReturnedImport,
};
use crate::errors::EvidenceError;
use crate::pending::main::write_pending::write_pending;
use crate::results::main::content_sha256::content_sha256;
use crate::results::main::load_receipt::load_receipt;
use crate::results::main::load_result::load_result;
use crate::results::models::ResultMetadata;
use crate::verify::_helpers::microsecond_evidence::with_microseconds;
use sqlbabel_compare::comparison::models::RowOrder;

/// The pending case's source SQL; its SHA-256 names it in journals.
const SOURCE_SQL: &str = "SELECT 1 AS r";
/// Its case hash.
const CASE_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000001";

/// A journal line answering the pending case, with `fields` added.
fn journal_line(fields: &serde_json::Value) -> serde_json::Value {
    let sql_sha256: String = Sha256::digest(SOURCE_SQL.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let mut line = serde_json::json!({
        "key": "cases/translation/functions/f.toml#t001",
        "construct": "db.functions.f",
        "kind": "translation",
        "case_hash": "recording-tool-hash",
        "sql_sha256": sql_sha256,
        "statement_id_sha256": "ab",
        "recorded_at": "2026-11-16T17:00:09+00:00",
    });
    line.as_object_mut().expect("the line is an object").extend(
        fields
            .as_object()
            .expect("the fields are an object")
            .clone(),
    );
    line
}

/// Imports `fields`' journal line for the one pending Databricks case, into `root/results`.
fn import(root: &Path, fields: &serde_json::Value) -> ImportSummary {
    try_import(root, fields).expect("the journal imports")
}

/// What importing `fields`' journal line for the one pending Databricks case did, or its error.
fn try_import(root: &Path, fields: &serde_json::Value) -> Result<ImportSummary, EvidenceError> {
    let pending = root.join("pending");
    std::fs::create_dir_all(&pending).expect("pending directory");
    let case = serde_json::json!({
        "format": 1,
        "case_hash": CASE_HASH,
        "case_reference": "translation/functions/f.toml#t001",
        "source_dialect": "databricks",
        "session_parameters": {},
        "pinned_parameters": {"ANSI_MODE": true, "TIMEZONE": "UTC"},
        "source_sql": SOURCE_SQL,
        "duckdb_version": "v2.0.0",
    });
    std::fs::write(pending.join(format!("{CASE_HASH}.json")), case.to_string())
        .expect("pending case written");
    let journal: PathBuf = root.join("out.journal.jsonl");
    std::fs::write(&journal, journal_line(fields).to_string()).expect("journal written");
    import_databricks_journal(&[journal], (&pending, &root.join("results")), "2026.45")
}

/// The one cell of a `type_text` column holding `cell`, as read back; `None` when left pending.
pub(crate) fn decoded_cell(type_text: &str, cell: Option<&str>) -> Option<CanonicalValue> {
    decoded_cell_from(None, type_text, cell)
}

/// The one cell of a `type_text` column holding `cell` decoded from `result_format`, as read back.
pub(crate) fn decoded_cell_from(
    result_format: Option<&str>,
    type_text: &str,
    cell: Option<&str>,
) -> Option<CanonicalValue> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let fields = serde_json::json!({
        "state": "SUCCEEDED",
        "columns": [{"name": "r", "type_name": "X", "type_text": type_text}],
        "rows": [[cell]],
        "row_count": 1,
        "truncated": false,
        "result_format": result_format,
    });
    import(directory.path(), &fields);
    let stored = load_result(&directory.path().join("results"), CASE_HASH).ok()??;
    let rows = canonical_rows(&stored.rows?.rows).ok()?;
    rows.first()?.first().cloned()
}

/// What importing `fields`' line twice does; a pending reason holding `fragment` becomes it.
pub(crate) fn outcome_of(fields: &serde_json::Value, fragment: Option<&str>) -> Outcome {
    let directory = tempfile::tempdir().expect("temporary directory");
    let first = import(directory.path(), fields);
    let second = import(directory.path(), fields);
    let stored = load_result(&directory.path().join("results"), CASE_HASH).expect("readable");
    let error = stored.and_then(|stored| stored.metadata.error);
    Outcome {
        environment: error
            .as_ref()
            .is_some_and(|error| error.environment.is_some()),
        sqlstate: error.and_then(|error| error.sqlstate),
        pending_reason: first.not_recordable.first().map(|(_, reason)| {
            fragment
                .filter(|fragment| reason.contains(fragment))
                .map_or_else(|| reason.clone(), str::to_owned)
        }),
        already_recorded: second.already_recorded,
    }
}

/// The `result_format` key of the metadata written for `fields`' line; `None` when it has none.
pub(crate) fn written_format(fields: &serde_json::Value) -> Option<serde_json::Value> {
    let directory = tempfile::tempdir().expect("temporary directory");
    import(directory.path(), fields);
    let path = directory
        .path()
        .join("results")
        .join(format!("{CASE_HASH}.json"));
    let text = std::fs::read_to_string(path).expect("a result is written");
    let metadata: serde_json::Value = serde_json::from_str(&text).expect("the metadata is JSON");
    metadata.get("result_format").cloned()
}

/// What importing `fields`' line did; an error holding `fragment` becomes it.
pub(crate) fn refusal_of(fields: &serde_json::Value, fragment: &str) -> Refusal {
    let directory = tempfile::tempdir().expect("temporary directory");
    let error = try_import(directory.path(), fields).err().map(|error| {
        let error = error.to_string();
        Some(fragment)
            .filter(|fragment| error.contains(fragment))
            .map_or(error.clone(), str::to_owned)
    });
    let results = directory.path().join("results");
    let written = std::fs::read_dir(results).map_or(0, Iterator::count);
    Refusal { error, written }
}

/// A journal line of one `type_text` column holding `cells`, decoded from `result_format`.
fn rows_line(type_text: &str, cells: &[&str], result_format: Option<&str>) -> serde_json::Value {
    let rows: Vec<[&str; 1]> = cells.iter().map(|cell| [*cell]).collect();
    serde_json::json!({
        "state": "SUCCEEDED",
        "columns": [{"name": "r", "type_name": "X", "type_text": type_text}],
        "rows": rows,
        "row_count": cells.len(),
        "truncated": false,
        "result_format": result_format,
    })
}

/// What verify judges an imported JSON result of `stored` against, beside an Arrow re-recording of `finer`.
pub(crate) fn read_with_microseconds(
    (type_text, stored): (&str, &[&str]),
    finer: Option<&[&str]>,
    fragment: &str,
) -> MicrosecondRead {
    let directory = tempfile::tempdir().expect("temporary directory");
    import(directory.path(), &rows_line(type_text, stored, None));
    let finer_root = directory.path().join(MICROSECOND_RESULTS_DIR);
    finer.into_iter().for_each(|cells| {
        let line = rows_line(type_text, cells, Some("ARROW_STREAM"));
        import(finer_root.parent().expect("a parent folder"), &line);
    });
    let loaded = load_result(&directory.path().join("results"), CASE_HASH)
        .expect("the stored result reads")
        .expect("the stored result exists");
    let read = with_microseconds((CASE_HASH, RowOrder::Bag), loaded, &finer_root);
    MicrosecondRead {
        receipt_named: read.as_ref().is_ok_and(|(_, receipt)| receipt.is_some()),
        value: read.as_ref().ok().and_then(|(judged, _)| {
            let rows = canonical_rows(&judged.rows.as_ref()?.rows).ok()?;
            rows.first()?.first().cloned()
        }),
        refusal: read.err().map(|error| {
            Some(fragment)
                .filter(|fragment| error.contains(fragment))
                .map_or(error.clone(), str::to_owned)
        }),
    }
}

/// Two Databricks effect cases running the same statement after different setups, so their SQL hashes alike.
const EFFECT_FORM: &str = r#"
category = "effect"
construct = "db.dml.insert-into.into"
session_profile = "dbx-default-v1"

[[case]]
id = "e001"
description = "an insert into an empty table"
columns = []
rows = []
setup = ["CREATE TABLE t (a INT)"]
tags = ["effect"]

[case.effect]
statements = ["INSERT INTO t VALUES (1)"]
state = [{ table = "t" }]

[[case]]
id = "e002"
description = "the same insert into a table holding a row"
columns = []
rows = []
setup = ["CREATE TABLE t (a INT)", "INSERT INTO t VALUES (0)"]
tags = ["effect"]

[case.effect]
statements = ["INSERT INTO t VALUES (1)"]
state = [{ table = "t" }]
"#;

/// The client an effect journal names, which the result's metadata keeps.
const EFFECT_CONNECTOR: &str = "databricks-sql-connector 4.2.5";

/// Imports one journal line answering `e001` with `outcomes` statement outcomes, each failing with `statement_error` where one is given, keyed as the recording tool keys pending cases, naming `e001`'s pending case hash when `own_hash` and `e002`'s otherwise: the effect receipts written, the cases left pending, whether `e002` got a result, and whether `e001`'s receipt reads back with its case's part hashes and its metadata names the journal's connector.
pub(crate) fn effect_import(
    outcomes: usize,
    own_hash: bool,
    statement_error: Option<&str>,
) -> (usize, usize, bool, bool) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases_dir = root.join("cases").join("translation").join("dml");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    std::fs::write(cases_dir.join("insert-into.toml"), EFFECT_FORM).expect("case file");
    let policy_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-databricks.toml");
    let policy = load_policy(&policy_path).expect("the Databricks policy is valid");
    let cases = load_cases(&root.join("cases"), &policy).expect("cases load");
    let (results, pending) = (root.join("results"), root.join("pending"));
    std::fs::create_dir_all(&results).expect("results directory");
    write_pending(&cases, &results, &pending, "v2.0.0").expect("pending written");
    let [first, second] = cases.as_slice() else {
        panic!("the form holds two cases");
    };
    let column = serde_json::json!([{ "name": "a", "type_name": "INT", "type_text": "INT" }]);
    let statement = statement_error.map_or_else(
        || serde_json::json!({ "state": "SUCCEEDED", "command": "INSERT", "affected_rows": 1 }),
        |message| {
            serde_json::json!({
                "state": "FAILED",
                "error": { "error_code": "BAD_REQUEST", "message": message },
            })
        },
    );
    let line = serde_json::json!({
        "key": format!("p:{}", first.reference),
        "construct": first.construct,
        "kind": "effect",
        "case_hash": "recording-tool-hash",
        "sql_sha256": content_sha256(first.source_sql.as_bytes()),
        "statement_id_sha256": "ab",
        "recorded_at": "2026-11-29T00:00:00+00:00",
        "state": "SUCCEEDED",
        "connector": EFFECT_CONNECTOR,
        "effect": {
            "case_hash": match own_hash {
                true => &first.hash,
                false => &second.hash,
            },
            "statements": vec![statement; outcomes],
            "before": [{ "columns": column, "rows": [], "row_count": 0 }],
            "after": [{ "columns": column, "rows": [["1"]], "row_count": 1 }],
        },
    });
    let journal = root.join("journal.jsonl");
    std::fs::write(&journal, line.to_string()).expect("journal written");
    let summary = import_databricks_journal(&[journal], (&pending, &results), "2026.47")
        .expect("the journal imports");
    let receipt = std::fs::read_to_string(results.join(format!("{}.json", first.hash)))
        .ok()
        .and_then(|text| serde_json::from_str::<ResultMetadata>(&text).ok())
        .filter(|metadata| metadata.connector == EFFECT_CONNECTOR)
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

/// A Databricks effect case recording the rows its statement returns: SHOW SCHEMAS through a pattern naming the schema it creates.
const RETURNING_FORM: &str = r#"
category = "effect"
construct = "db.utility.show-schemas"
session_profile = "dbx-default-v1"

[[case]]
id = "e001"
description = "the schema the case creates, listed"
columns = []
rows = []
setup = ["CREATE TABLE t (a INT)", "CREATE SCHEMA s1"]
tags = ["effect"]

[case.effect]
statements = ["SHOW SCHEMAS LIKE 's1'"]
unchanged = true
returning = true
state = [{ table = "t" }]
"#;

/// The schema the recorder runs the returning case in.
const RUN_SCHEMA: &str = "sqb_e2_r1_a0001";

/// Imports one journal line answering the returning case, its statement returning `rows` under `columns` and the recorder naming its runs as `names` (none when null): the returned rows as the receipt's Arrow file holds them, a null cell as `NULL`, and why the line records no result, if it does not.
pub(crate) fn returned_import(
    columns: &[&str],
    rows: &[&[Option<&str>]],
    names: serde_json::Value,
) -> ReturnedImport {
    let typed: Vec<serde_json::Value> = columns
        .iter()
        .map(|name| serde_json::json!({ "name": name, "type_name": "STRING", "type_text": "STRING" }))
        .collect();
    let statement = serde_json::json!({
        "state": "SUCCEEDED",
        "command": "SHOW",
        "returned": { "columns": typed, "rows": rows, "row_count": rows.len() },
    });
    let (directory, hash, refusals) = returning_line_import(&statement, names);
    let written = directory
        .path()
        .join("results")
        .join(format!("{hash}.s0.arrow"));
    let rows: Vec<Vec<String>> = written_files(directory.path(), &written)
        .iter()
        .flat_map(|path| arrow_rows(path))
        .collect();
    ReturnedImport { rows, refusals }
}

/// Imports one journal line answering the returning case, its statement failing with `message` and the recorder naming its runs as `names` (none when null): the message the receipt stores, as its one row, and why the line records no result, if it does not.
pub(crate) fn failed_import(message: &str, names: serde_json::Value) -> ReturnedImport {
    let statement = serde_json::json!({ "state": "FAILED", "error": { "message": message } });
    let (directory, hash, refusals) = returning_line_import(&statement, names);
    let receipt = directory
        .path()
        .join("results")
        .join(format!("{hash}.effect.json"));
    let rows: Vec<Vec<String>> = written_files(directory.path(), &receipt)
        .iter()
        .map(|path| std::fs::read_to_string(path).expect("the receipt reads"))
        .map(|text| serde_json::from_str::<serde_json::Value>(&text).expect("the receipt is JSON"))
        .map(|receipt| {
            vec![
                receipt["outcomes"][0]["error"]["message"]
                    .as_str()
                    .expect("the statement's error has a message")
                    .to_owned(),
            ]
        })
        .collect();
    ReturnedImport { rows, refusals }
}

/// `path` when the import under `root` wrote it, else nothing.
fn written_files(root: &Path, path: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(root.join("results"))
        .expect("the results directory reads")
        .map(|entry| entry.expect("a results entry").path())
        .filter(|written| written == path)
        .collect()
}

/// Imports one journal line answering the returning case with `statement` under the recorder's `names`: the directory it wrote into, the case's hash, and why the line records no result, if it does not.
fn returning_line_import(
    statement: &serde_json::Value,
    names: serde_json::Value,
) -> (tempfile::TempDir, String, Vec<String>) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases_dir = root.join("cases").join("translation").join("utility");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    std::fs::write(cases_dir.join("show-schemas.toml"), RETURNING_FORM).expect("case file");
    let policy_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-databricks.toml");
    let policy = load_policy(&policy_path).expect("the Databricks policy is valid");
    let cases = load_cases(&root.join("cases"), &policy).expect("cases load");
    let (results, pending) = (root.join("results"), root.join("pending"));
    std::fs::create_dir_all(&results).expect("results directory");
    write_pending(&cases, &results, &pending, "v2.0.0").expect("pending written");
    let [case] = cases.as_slice() else {
        panic!("the form holds one case");
    };
    let probe = serde_json::json!([{ "columns": [{ "name": "a", "type_name": "INT", "type_text": "INT" }], "rows": [], "row_count": 0 }]);
    let effect = serde_json::json!({
        "case_hash": case.hash,
        "names": names,
        "statements": [statement],
        "before": probe,
        "after": probe,
    });
    let line = serde_json::json!({
        "key": format!("p:{}", case.reference),
        "construct": case.construct,
        "kind": "effect",
        "case_hash": "recording-tool-hash",
        "sql_sha256": content_sha256(case.source_sql.as_bytes()),
        "statement_id_sha256": "ab",
        "recorded_at": "2026-12-03T00:00:00+00:00",
        "state": "SUCCEEDED",
        "connector": EFFECT_CONNECTOR,
        "effect": effect,
    });
    let journal = root.join("journal.jsonl");
    std::fs::write(&journal, line.to_string()).expect("journal written");
    let summary = import_databricks_journal(&[journal], (&pending, &results), "2026.47")
        .expect("the journal imports");
    let refusals: Vec<String> = summary
        .not_recordable
        .iter()
        .map(|(_, reason)| reason.clone())
        .collect();
    let hash = case.hash.clone();
    (directory, hash, refusals)
}

/// The message a translation case's result stores after importing `fields`' line, or none when the line records no result.
pub(crate) fn stored_message(fields: &serde_json::Value) -> Option<String> {
    let directory = tempfile::tempdir().expect("temporary directory");
    import(directory.path(), fields);
    let stored = load_result(&directory.path().join("results"), CASE_HASH).expect("readable");
    stored.and_then(|stored| stored.metadata.error?.message)
}

/// The rows of the Arrow file at `path`, each cell as text and a null as `NULL`.
fn arrow_rows(path: &Path) -> Vec<Vec<String>> {
    let file = std::fs::File::open(path).expect("the returned rows are written");
    let reader = arrow::ipc::reader::FileReader::try_new(file, None).expect("an Arrow file");
    let options = arrow::util::display::FormatOptions::new().with_null("NULL");
    let mut read: Vec<Vec<String>> = Vec::new();
    for batch in reader {
        let batch = batch.expect("a batch");
        let cells: Vec<arrow::util::display::ArrayFormatter> = batch
            .columns()
            .iter()
            .map(|column| {
                arrow::util::display::ArrayFormatter::try_new(column.as_ref(), &options)
                    .expect("a column formats as text")
            })
            .collect();
        for row in 0..batch.num_rows() {
            read.push(
                cells
                    .iter()
                    .map(|cell| cell.value(row).to_string())
                    .collect(),
            );
        }
    }
    read
}

/// The names the recorder ran the returning case under, its schema `s1` created as its run schema followed by `_s1`.
pub(crate) fn run_names() -> serde_json::Value {
    serde_json::json!({
        "home_catalog": "workspace",
        "schema": RUN_SCHEMA,
        "created": { "s1": format!("{RUN_SCHEMA}_s1") },
    })
}

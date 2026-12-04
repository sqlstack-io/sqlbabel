use std::path::Path;

use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::cases::main::effect_parts::effect_parts;
use crate::cases::main::load_cases::load_cases;
use crate::pending::main::write_pending::write_pending;
use crate::pending::models::PendingCase;
use crate::postgres::journal::main::import_postgres_journal::import_postgres_journal;
use crate::postgres::journal::models::{JournalColumn, JournalRow};
use crate::results::main::content_sha256::content_sha256;
use crate::results::main::load_receipt::load_receipt;
use crate::results::models::{ClockReadings, ResultMetadata};

/// Two effect cases running the same statement after different setups, so their SQL hashes alike.
const EFFECT_FORM: &str = r#"
category = "effect"
construct = "pg.dml.insert"
session_profile = "pg-default-v1"

[[case]]
id = "e001"
description = "an insert into an empty table"
columns = []
rows = []
setup = ["CREATE TABLE t (a integer)"]
tags = ["effect"]

[case.effect]
statements = ["INSERT INTO t VALUES (1)"]
state = [{ table = "t" }]

[[case]]
id = "e002"
description = "the same insert into a table holding a row"
columns = []
rows = []
setup = ["CREATE TABLE t (a integer)", "INSERT INTO t VALUES (0)"]
tags = ["effect"]

[case.effect]
statements = ["INSERT INTO t VALUES (1)"]
state = [{ table = "t" }]
"#;

/// What `effect_import` takes for a statement the server answered with no result set.
pub(crate) const NO_RESULT_SET: &str = "no result set";

/// Imports one journal line answering `e001` with `outcomes` statement outcomes, naming `e001`'s pending case hash when `own_hash` and `e002`'s otherwise, `e001`'s effect table holding the line `returning` after its statements and the line's statement the `returned` rows as JSON, `null` for none, `NO_RESULT_SET` for a statement answered with no result set, or `NO_RESULT_SET:` before rows for a line claiming both: the effect receipts written, the cases left pending, whether `e002` got a result, and whether `e001`'s receipt reads back with its case's part hashes and as many returned readings as it records.
pub(crate) fn effect_import(
    (outcomes, own_hash): (usize, bool),
    (returning, returned): (&str, &str),
) -> (usize, usize, bool, bool) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let root = directory.path();
    let cases_dir = root.join("cases").join("translation").join("dml");
    std::fs::create_dir_all(&cases_dir).expect("cases directory");
    let statements = "statements = [\"INSERT INTO t VALUES (1)\"]\n";
    let form = EFFECT_FORM.replacen(statements, &format!("{statements}{returning}"), 1);
    std::fs::write(cases_dir.join("insert.toml"), form).expect("case file");
    let policy_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-postgres.toml");
    let policy = load_policy(&policy_path).expect("the PostgreSQL policy is valid");
    let cases = load_cases(&root.join("cases"), &policy).expect("cases load");
    let (results, pending) = (root.join("results"), root.join("pending"));
    std::fs::create_dir_all(&results).expect("results directory");
    write_pending(&cases, &results, &pending, "v2.0.0").expect("pending written");
    let [first, second] = cases.as_slice() else {
        panic!("the form holds two cases");
    };
    let column = serde_json::json!([{ "name": "a", "type_name": "INT4", "type_text": "integer" }]);
    let (no_result_set, returned) = match returned.strip_prefix(NO_RESULT_SET) {
        Some(rows) => (true, rows.trim_start_matches(':').trim()),
        None => (false, returned),
    };
    let returned: serde_json::Value = match returned.is_empty() {
        true => serde_json::Value::Null,
        false => serde_json::from_str(returned).expect("returned rows"),
    };
    let rows_returned = returned.is_object();
    let statement = serde_json::json!({
        "state": "SUCCEEDED", "command": "INSERT", "affected_rows": 1, "returned": returned,
        "no_result_set": no_result_set
    });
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
            "statements": vec![statement; outcomes],
            "before": [{ "columns": column, "rows": [], "row_count": 0 }],
            "after": [{ "columns": column, "rows": [["1"]], "row_count": 1 }],
        },
    });
    let journal = root.join("journal.jsonl");
    std::fs::write(&journal, line.to_string()).expect("journal written");
    let summary = import_postgres_journal(&[journal], (&pending, &results), "18.6")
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
                && loaded.returned.iter().flatten().count()
                    == usize::from(!returning.is_empty() && rows_returned)
        });
    (
        summary.effects,
        summary.not_recordable.len(),
        results.join(format!("{}.json", second.hash)).exists(),
        receipt,
    )
}

/// A pending case reading the clock, with a clock bound when `clock`.
pub(crate) fn clock_pending_case(clock: bool) -> PendingCase {
    let case = serde_json::json!({
        "format": 1,
        "case_hash": "h",
        "case_reference": "now.toml#h001",
        "source_dialect": "postgres",
        "session_parameters": {},
        "source_sql": "SELECT now()",
        "duckdb_version": "v2.0.0",
        "clock": clock.then_some("statement"),
    });
    serde_json::from_value(case).expect("pending case")
}

/// A result column of `type_text`.
pub(crate) fn journal_column(type_text: &str) -> JournalColumn {
    JournalColumn {
        name: "c".to_owned(),
        type_name: "X".to_owned(),
        type_text: type_text.to_owned(),
    }
}

/// A succeeded journal line whose columns are a `timestamp(3) with time zone` and an `integer`, with `readings` before and after the query when given.
pub(crate) fn clock_journal_row(readings: Option<(i64, i64)>) -> JournalRow {
    let line = serde_json::json!({
        "key": "now.toml#h001",
        "construct": "pg.functions.datetime.now",
        "sql_sha256": "s",
        "recorded_at": "2026-11-30T12:00:00Z",
        "state": "SUCCEEDED",
        "columns": [
            { "name": "c", "type_name": "TIMESTAMPTZ", "type_text": "timestamp(3) with time zone" },
            { "name": "n", "type_name": "INT4", "type_text": "integer" },
        ],
        "clock": readings.map(|(before, after)| serde_json::json!({ "before_micros": before, "after_micros": after })),
    });
    serde_json::from_value(line).expect("journal line")
}

/// `before` and `after` as read from `clock_journal_row`, with its columns' precisions.
pub(crate) fn clock_journal_readings(before_micros: i64, after_micros: i64) -> ClockReadings {
    ClockReadings {
        before_micros,
        after_micros,
        precisions: vec![Some(3), None],
    }
}

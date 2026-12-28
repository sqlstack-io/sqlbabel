use std::collections::BTreeMap;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::steps::_helpers::hashes::receipt_sha256;
use crate::steps::_helpers::proven::proven;
use crate::steps::constants::RECEIPT_FORMAT;
use crate::steps::models::{CurrentSteps, Mutation, StepClass, StepLowering, StepReceipt};

/// The step and writer every test proof is for.
const PROVEN: (&str, &str) = ("test.pair", "clickhouse");

fn sha(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn wrote(dir: &Path, name: &str, text: &str) -> String {
    std::fs::write(dir.join(name), text).expect("the proof file is written");
    sha(text)
}

/// A valid proof in `dir`: two DuckDB versions and the writer agree, and three mutations differ.
fn valid_proof(dir: &Path) -> StepReceipt {
    let results = wrote(dir, "writer.jsonl", "[1]\n[null]\n");
    let duckdb: BTreeMap<String, String> = ["2.0.0", "2.0.1"]
        .into_iter()
        .map(|v| {
            (
                v.to_owned(),
                wrote(dir, &format!("duckdb-{v}.jsonl"), "[1]\n[null]\n"),
            )
        })
        .collect();
    let mutations: Vec<Mutation> = ["unsigned divisor", "dropped guard", "wrong rounding"]
        .into_iter()
        .enumerate()
        .map(|(k, name)| Mutation {
            name: name.to_owned(),
            lowering: format!("mutation-{k}.sql"),
            lowering_sha256: wrote(dir, &format!("mutation-{k}.sql"), &format!("a / b + {k}")),
            results: format!("mutation-{k}.jsonl"),
            results_sha256: wrote(dir, &format!("mutation-{k}.jsonl"), &format!("[{k}]\n")),
            guards_sha256: String::new(),
        })
        .collect();
    StepReceipt {
        format: RECEIPT_FORMAT.to_owned(),
        step: PROVEN.0.to_owned(),
        writer: PROVEN.1.to_owned(),
        engine: "ClickHouse 26.1.12.23".to_owned(),
        settings: BTreeMap::new(),
        inputs_sha256: wrote(dir, "inputs.jsonl", "[2, 2]\n[null, 1]\n"),
        lowering_sha256: wrote(dir, "lowering.sql", "a / b"),
        duckdb_lowering_sha256: wrote(dir, "duckdb.sql", DUCKDB_PAIR),
        duckdb,
        writer_results_sha256: results,
        mutations,
        guards: BTreeMap::new(),
        guard_rows_sha256: String::new(),
        duckdb_guards: BTreeMap::new(),
        writer_guards_sha256: String::new(),
        runs: Vec::new(),
        class: None,
        receipt_sha256: String::new(),
    }
}

/// `receipt` with its own hash recorded.
pub(crate) fn hashed(receipt: StepReceipt) -> StepReceipt {
    let receipt_sha256 = receipt_sha256(&receipt).expect("the receipt serializes");
    StepReceipt {
        receipt_sha256,
        ..receipt
    }
}

/// Writes `receipt` as the proof's receipt.
fn write_receipt(dir: &Path, receipt: &StepReceipt) {
    let text = serde_json::to_string_pretty(receipt).expect("the receipt serializes");
    std::fs::write(dir.join("receipt.json"), text).expect("the receipt is written");
}

/// Writes a valid proof of `test.pair` for ClickHouse, with lowering `a / b`, into `dir`.
pub(crate) fn wrote_valid_proof(dir: &Path) {
    std::fs::create_dir_all(dir).expect("the proof directory");
    write_receipt(dir, &hashed(valid_proof(dir)));
}

/// Supersede a valid division proof with one that guards the divisor.
pub(crate) fn revised_division(dir: &Path) {
    wrote_valid_proof(dir);
    let next = dir.join("receipts/1");
    std::fs::create_dir_all(&next).expect("revision directory");
    let mut receipt = valid_proof(&next);
    let metadata =
        serde_json::json!({"supersedes": receipt.inputs_sha256, "reason": "Guard zero divisors"});
    wrote(&next, "revision.json", &metadata.to_string());
    wrote(&next, "run.json", "{}");
    wrote(
        &next,
        "writer.run.sql",
        "SELECT a / nullIf(b, 0) FROM inputs",
    );
    for k in 0..receipt.mutations.len() {
        wrote(
            &next,
            &format!("mutation-{k}.run.sql"),
            &format!("SELECT a / b + {k} FROM inputs"),
        );
    }
    receipt.lowering_sha256 = wrote(&next, "lowering.sql", "a / nullIf(b, 0)");
    write_receipt(&next, &hashed(receipt));
}

/// Why checking a valid proof fails once `edited` changes its hashed receipt and `overwritten` files are rewritten; `None` when it proves the step.
pub(crate) fn checked_reason(
    edited: fn(StepReceipt) -> StepReceipt,
    overwritten: &[(&str, &str)],
) -> Option<String> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let receipt = edited(hashed(valid_proof(dir.path())));
    write_receipt(dir.path(), &receipt);
    overwritten.iter().for_each(|(name, text)| {
        std::fs::write(dir.path().join(name), text).expect("the file is overwritten");
    });
    proven(dir.path(), PROVEN).err()
}

/// The DuckDB lowering the valid proof ran.
const DUCKDB_PAIR: &str = "CASE WHEN b = 0 THEN NULL ELSE a / b END";

/// What the valid proof proved, with `writer` as the writer's lowering.
fn lowered(writer: &str) -> StepLowering {
    StepLowering {
        writer: writer.to_owned(),
        settings: BTreeMap::new(),
        duckdb: DUCKDB_PAIR.to_owned(),
        guards: BTreeMap::new(),
    }
}

/// A writer with no lowering of any step.
pub(crate) fn no_lowering(_writer: &str, _step: &str) -> Option<StepLowering> {
    None
}

/// A writer lowering every step as the valid proof proved it.
pub(crate) fn proven_lowering(_writer: &str, _step: &str) -> Option<StepLowering> {
    Some(lowered("a / b"))
}

/// A writer lowering every step other than the valid proof proved it.
pub(crate) fn changed_lowering(_writer: &str, _step: &str) -> Option<StepLowering> {
    Some(lowered("a / nullIf(b, 0)"))
}

/// A writer that now lowers the step under a setting the proof did not run under.
pub(crate) fn changed_settings(_writer: &str, _step: &str) -> Option<StepLowering> {
    Some(StepLowering {
        settings: BTreeMap::from([("allow_simdjson".to_owned(), "0".to_owned())]),
        ..lowered("a / b")
    })
}

/// A step whose DuckDB block now writes another lowering than the proof ran.
pub(crate) fn changed_duckdb(_writer: &str, _step: &str) -> Option<StepLowering> {
    Some(StepLowering {
        duckdb: "a / nullif(b, 0)".to_owned(),
        ..lowered("a / b")
    })
}

/// A step that now carries a guard the proof never ran.
pub(crate) fn changed_guards(_writer: &str, _step: &str) -> Option<StepLowering> {
    Some(StepLowering {
        guards: BTreeMap::from([(
            "zero divisor".to_owned(),
            "sqlbabel:100#?: Division by zero".to_owned(),
        )]),
        ..lowered("a / b")
    })
}

/// The current steps, all of fixed types, whose writers lower them as `lowering` does.
pub(crate) fn fixed(lowering: fn(&str, &str) -> Option<StepLowering>) -> CurrentSteps {
    CurrentSteps {
        lowering,
        classes: |_, _| Ok(None),
        listed: |_, _| Vec::new(),
    }
}

pub(crate) const CLASS_KEY_SHA256: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// A writer with one class of `test.typed`, whose one member is NUMBER(8,2) and NUMBER(10,0).
pub(crate) fn one_class(_writer: &str, step: &str) -> Result<Option<Vec<StepClass>>, String> {
    Ok(matches!(step, "test.typed").then(|| {
        vec![StepClass {
            key_sha256: CLASS_KEY_SHA256.to_owned(),
            members: vec![(
                vec![(8, 2), (10, 0), (19, 8)],
                StepLowering {
                    writer: "a / b".to_owned(),
                    settings: std::collections::BTreeMap::new(),
                    duckdb: "a / b".to_owned(),
                    guards: std::collections::BTreeMap::new(),
                },
            )],
            sites: ["number(8,2),number(10,0)".to_owned()].into(),
        }]
    }))
}

/// A writer that lowers no tuple of `test.typed`.
pub(crate) fn no_class(_writer: &str, step: &str) -> Result<Option<Vec<StepClass>>, String> {
    Ok((step == "test.typed").then(Vec::new))
}

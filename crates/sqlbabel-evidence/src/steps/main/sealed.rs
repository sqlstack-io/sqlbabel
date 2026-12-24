//! `sealed`: the receipt of a step proof a prover ran, once every run it needs wrote its results and the proof holds.

use std::path::Path;

use std::collections::BTreeMap;

use crate::steps::_helpers::guards::{guards_hold, json_lines};
use crate::steps::_helpers::hashes::{file_sha256, receipt_sha256};
use crate::steps::_helpers::rules::{guard_results, proof_holds};
use crate::steps::constants::{
    DUCKDB_LOWERING_FILE, GUARDS_FILE, INPUTS_FILE, LOWERING_FILE, RECEIPT_FILE, RECEIPT_FORMAT,
    WRITER_GUARDS_FILE, WRITER_RESULTS_FILE,
};
use crate::steps::main::guard_outcome::guard_outcome;
use crate::steps::models::{GuardOutcome, GuardRow, Mutation, ProofRun, StepReceipt};

/// Writes and returns the receipt of `run` in its proof directory `dir`. Refuses, writing no receipt, when the warehouse run, a pinned DuckDB version's run or a mutation's run left no results, when no warehouse is named, or when the results do not prove the step. For a step with guards it first writes the writer's and each mutation's guard outcomes from the warehouse's output for each guard row, `<run>.guard-<i>.jsonl`.
pub fn sealed(dir: &Path, run: &ProofRun) -> Result<StepReceipt, String> {
    if run.engine.is_empty() {
        return Err("the writer's lowering has not run on a warehouse".to_owned());
    }
    let guarded = !run.guards.is_empty();
    if guarded {
        let rows: Vec<GuardRow> = json_lines(dir, GUARDS_FILE)?;
        outcomes(dir, ("writer", WRITER_GUARDS_FILE), rows.len(), &run.guards)?;
        for k in 0..run.mutations.len() {
            let name = guard_results(&format!("mutation-{k}.jsonl"));
            outcomes(
                dir,
                (&format!("mutation-{k}"), &name),
                rows.len(),
                &run.guards,
            )?;
        }
    }
    let duckdb = run
        .duckdb
        .iter()
        .map(|version| {
            Ok((
                version.clone(),
                file_sha256(dir, &format!("duckdb-{version}.jsonl"))?,
            ))
        })
        .collect::<Result<_, String>>()?;
    let mutations = run
        .mutations
        .iter()
        .enumerate()
        .map(|(k, name)| {
            let (lowering, results) = (format!("mutation-{k}.sql"), format!("mutation-{k}.jsonl"));
            Ok(Mutation {
                name: name.clone(),
                lowering_sha256: file_sha256(dir, &lowering)?,
                results_sha256: file_sha256(dir, &results)?,
                guards_sha256: match guarded {
                    true => file_sha256(dir, &guard_results(&results))?,
                    false => String::new(),
                },
                lowering,
                results,
            })
        })
        .collect::<Result<_, String>>()?;
    let receipt = StepReceipt {
        format: RECEIPT_FORMAT.to_owned(),
        step: run.step.clone(),
        writer: run.writer.clone(),
        engine: run.engine.clone(),
        settings: run.settings.clone(),
        inputs_sha256: file_sha256(dir, INPUTS_FILE)?,
        lowering_sha256: file_sha256(dir, LOWERING_FILE)?,
        duckdb_lowering_sha256: file_sha256(dir, DUCKDB_LOWERING_FILE)?,
        duckdb,
        writer_results_sha256: file_sha256(dir, WRITER_RESULTS_FILE)?,
        mutations,
        guards: run.guards.clone(),
        guard_rows_sha256: hashed(guarded, dir, GUARDS_FILE)?,
        duckdb_guards: match guarded {
            true => run
                .duckdb
                .iter()
                .map(|version| {
                    Ok((
                        version.clone(),
                        file_sha256(dir, &format!("duckdb-{version}.guards.jsonl"))?,
                    ))
                })
                .collect::<Result<_, String>>()?,
            false => BTreeMap::new(),
        },
        writer_guards_sha256: hashed(guarded, dir, WRITER_GUARDS_FILE)?,
        receipt_sha256: String::new(),
    };
    proof_holds(&receipt)?;
    guards_hold(dir, &receipt)?;
    let receipt = StepReceipt {
        receipt_sha256: receipt_sha256(&receipt)?,
        ..receipt
    };
    let text = serde_json::to_string_pretty(&receipt).map_err(|error| error.to_string())?;
    std::fs::write(dir.join(RECEIPT_FILE), text + "\n")
        .map_err(|error| format!("{RECEIPT_FILE}: {error}"))?;
    Ok(receipt)
}

/// File `name`'s hash when the step has guards, else nothing.
fn hashed(guarded: bool, dir: &Path, name: &str) -> Result<String, String> {
    match guarded {
        true => file_sha256(dir, name),
        false => Ok(String::new()),
    }
}

/// Writes `out`, the outcome of each of the `rows` guard rows the run `stem` gave, from its output `<stem>.guard-<i>.jsonl`: one row of one value, or one `{"error": text}` line.
fn outcomes(
    dir: &Path,
    (stem, out): (&str, &str),
    rows: usize,
    guards: &BTreeMap<String, String>,
) -> Result<(), String> {
    let mut text = String::new();
    for i in 0..rows {
        let name = format!("{stem}.guard-{i}.jsonl");
        let lines: Vec<serde_json::Value> = json_lines(dir, &name)?;
        let outcome: GuardOutcome = match lines.as_slice() {
            [serde_json::Value::Object(error)] => match error.get("error").and_then(|e| e.as_str())
            {
                Some(error) => guard_outcome(Err(error), guards),
                None => return Err(format!("{name} holds neither one value nor an error")),
            },
            [serde_json::Value::Array(row)] => match row.as_slice() {
                [serde_json::Value::Null] => guard_outcome(Ok(None), guards),
                [serde_json::Value::String(value)] => {
                    guard_outcome(Ok(Some(value.clone())), guards)
                }
                _ => return Err(format!("{name} holds neither one value nor an error")),
            },
            _ => return Err(format!("{name} holds neither one value nor an error")),
        };
        text += &serde_json::to_string(&outcome).map_err(|error| error.to_string())?;
        text.push('\n');
    }
    std::fs::write(dir.join(out), text).map_err(|error| format!("{out}: {error}"))
}

//! `sealed`: the receipt of a step proof a prover ran, once every run it needs wrote its results and the proof holds.

use std::collections::BTreeMap;
use std::path::Path;

use crate::steps::_helpers::guards::guards_hold;
use crate::steps::_helpers::hashes::{file_sha256, receipt_sha256};
use crate::steps::_helpers::rules::proof_holds;
use crate::steps::_helpers::sealing::{
    duckdb_hashes, guard_outcomes, hashed, mutation_hashes, warehouse_runs,
};
use crate::steps::constants::{
    DUCKDB_LOWERING_FILE, GUARDS_FILE, INPUTS_FILE, LOWERING_FILE, RECEIPT_FILE, RECEIPT_FORMAT,
    WRITER_GUARDS_FILE, WRITER_RESULTS_FILE,
};
use crate::steps::models::{ProofRun, StepReceipt};

/// Writes and returns the receipt of `run` in its proof directory `dir`. Refuses, writing no receipt, when the warehouse run, a pinned DuckDB version's run or a mutation's run left no results, when no warehouse is named, when the warehouse answered a query from its cache, or when the results do not prove the step. For a step with guards it first writes the writer's and each mutation's guard outcomes from the warehouse's output for each guard row, `<run>.guard-<i>.jsonl`.
pub fn sealed(dir: &Path, run: &ProofRun) -> Result<StepReceipt, String> {
    if run.engine.is_empty() {
        return Err("the writer's lowering has not run on a warehouse".to_owned());
    }
    let guarded = !run.guards.is_empty();
    if guarded {
        guard_outcomes(dir, run)?;
    }
    let duckdb = duckdb_hashes(dir, &run.duckdb, "jsonl")?;
    let mutations = mutation_hashes(dir, run)?;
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
            true => duckdb_hashes(dir, &run.duckdb, "guards.jsonl")?,
            false => BTreeMap::new(),
        },
        writer_guards_sha256: hashed(guarded, dir, WRITER_GUARDS_FILE)?,
        runs: warehouse_runs(dir)?,
        class: run.class.clone(),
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

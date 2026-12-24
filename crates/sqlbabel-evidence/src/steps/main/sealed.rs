//! `sealed`: the receipt of a step proof a prover ran, once every run it needs wrote its results and the proof holds.

use std::path::Path;

use crate::steps::_helpers::hashes::{file_sha256, receipt_sha256};
use crate::steps::_helpers::rules::proof_holds;
use crate::steps::constants::{
    DUCKDB_LOWERING_FILE, INPUTS_FILE, LOWERING_FILE, RECEIPT_FILE, RECEIPT_FORMAT,
    WRITER_RESULTS_FILE,
};
use crate::steps::models::{Mutation, ProofRun, StepReceipt};

/// Writes and returns the receipt of `run` in its proof directory `dir`. Refuses, writing nothing, when the warehouse run, a pinned DuckDB version's run or a mutation's run left no results, when no warehouse is named, or when the results do not prove the step.
pub fn sealed(dir: &Path, run: &ProofRun) -> Result<StepReceipt, String> {
    if run.engine.is_empty() {
        return Err("the writer's lowering has not run on a warehouse".to_owned());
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
        receipt_sha256: String::new(),
    };
    proof_holds(&receipt)?;
    let receipt = StepReceipt {
        receipt_sha256: receipt_sha256(&receipt)?,
        ..receipt
    };
    let text = serde_json::to_string_pretty(&receipt).map_err(|error| error.to_string())?;
    std::fs::write(dir.join(RECEIPT_FILE), text + "\n")
        .map_err(|error| format!("{RECEIPT_FILE}: {error}"))?;
    Ok(receipt)
}

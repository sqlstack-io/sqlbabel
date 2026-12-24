//! The rules a step proof's receipt and files must hold.

use std::collections::BTreeSet;
use std::path::Path;

use crate::steps::_helpers::hashes::file_sha256;
use crate::steps::constants::{
    DUCKDB_LOWERING_FILE, GUARDS_FILE, INPUTS_FILE, LOWERING_FILE, MIN_MUTATIONS,
    WRITER_GUARDS_FILE, WRITER_RESULTS_FILE,
};
use crate::steps::models::StepReceipt;

/// Whether every file the receipt names in `dir` has the hash it records.
pub(crate) fn files_hold(dir: &Path, receipt: &StepReceipt) -> Result<(), String> {
    let versions = receipt
        .duckdb
        .iter()
        .map(|(version, hash)| (format!("duckdb-{version}.jsonl"), hash.as_str()));
    let mutations = receipt.mutations.iter().flat_map(|m| {
        [
            (m.lowering.clone(), m.lowering_sha256.as_str()),
            (m.results.clone(), m.results_sha256.as_str()),
        ]
    });
    let named = [
        (INPUTS_FILE.to_owned(), receipt.inputs_sha256.as_str()),
        (LOWERING_FILE.to_owned(), receipt.lowering_sha256.as_str()),
        (
            DUCKDB_LOWERING_FILE.to_owned(),
            receipt.duckdb_lowering_sha256.as_str(),
        ),
        (
            WRITER_RESULTS_FILE.to_owned(),
            receipt.writer_results_sha256.as_str(),
        ),
    ];
    let guarded = !receipt.guards.is_empty();
    let guard_files = if guarded {
        let versions = receipt
            .duckdb_guards
            .iter()
            .map(|(version, hash)| (format!("duckdb-{version}.guards.jsonl"), hash.as_str()));
        let mutations = receipt
            .mutations
            .iter()
            .map(|m| (guard_results(&m.results), m.guards_sha256.as_str()));
        [
            (GUARDS_FILE.to_owned(), receipt.guard_rows_sha256.as_str()),
            (
                WRITER_GUARDS_FILE.to_owned(),
                receipt.writer_guards_sha256.as_str(),
            ),
        ]
        .into_iter()
        .chain(versions)
        .chain(mutations)
        .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    for (name, recorded) in named
        .into_iter()
        .chain(versions)
        .chain(mutations)
        .chain(guard_files)
    {
        if file_sha256(dir, &name)? != recorded {
            return Err(format!("{name} does not have the hash its receipt records"));
        }
    }
    Ok(())
}

/// The guard outcomes file beside a mutation's results file `results`: `mutation-<k>.guards.jsonl`.
pub(crate) fn guard_results(results: &str) -> String {
    format!("{}.guards.jsonl", results.trim_end_matches(".jsonl"))
}

/// Whether the receipt shows a proof: every DuckDB version and the writer agree, on the inputs and on any guard rows, and enough distinct mutations of the lowering disagree on one or the other.
pub(crate) fn proof_holds(receipt: &StepReceipt) -> Result<(), String> {
    let expected = &receipt.writer_results_sha256;
    if receipt.duckdb.is_empty() {
        return Err("no DuckDB version ran the step's DuckDB lowering".to_owned());
    }
    if let Some((version, _)) = receipt.duckdb.iter().find(|(_, hash)| *hash != expected) {
        return Err(format!(
            "DuckDB {version}'s results differ from the writer's"
        ));
    }
    let guarded = !receipt.guards.is_empty();
    let guards = &receipt.writer_guards_sha256;
    let versions_ran: BTreeSet<&String> = receipt.duckdb.keys().collect();
    match guarded {
        true if receipt.duckdb_guards.keys().collect::<BTreeSet<_>>() != versions_ran
            || guards.is_empty() =>
        {
            return Err("every DuckDB version and the writer must run the guard rows".to_owned());
        }
        true => {
            if let Some((version, _)) = receipt
                .duckdb_guards
                .iter()
                .find(|(_, hash)| *hash != guards)
            {
                return Err(format!(
                    "DuckDB {version}'s guard outcomes differ from the writer's"
                ));
            }
        }
        false
            if !receipt.duckdb_guards.is_empty()
                || !guards.is_empty()
                || !receipt.guard_rows_sha256.is_empty()
                || receipt
                    .mutations
                    .iter()
                    .any(|m| !m.guards_sha256.is_empty()) =>
        {
            return Err("guard outcomes are recorded for a step without guards".to_owned());
        }
        false => {}
    }
    let names: BTreeSet<&str> = receipt.mutations.iter().map(|m| m.name.as_str()).collect();
    let lowerings: BTreeSet<&str> = receipt
        .mutations
        .iter()
        .map(|m| m.lowering_sha256.as_str())
        .collect();
    if names.len() < MIN_MUTATIONS
        || names.len() != receipt.mutations.len()
        || lowerings.len() != names.len()
    {
        return Err(format!(
            "the proof needs at least {MIN_MUTATIONS} distinct mutations"
        ));
    }
    if let Some(m) = receipt.mutations.iter().find(|m| {
        m.lowering_sha256 == receipt.lowering_sha256
            || (m.results_sha256 == *expected && (!guarded || m.guards_sha256 == *guards))
    }) {
        return Err(format!("mutation `{}` gives the proven results", m.name));
    }
    Ok(())
}

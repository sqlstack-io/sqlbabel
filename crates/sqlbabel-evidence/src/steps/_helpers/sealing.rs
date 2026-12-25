//! Writing a proof's guard outcomes and hashing the files and runs its receipt records.

use std::collections::BTreeMap;
use std::path::Path;

use crate::steps::_helpers::guards::json_lines;
use crate::steps::_helpers::hashes::file_sha256;
use crate::steps::_helpers::rules::guard_results;
use crate::steps::constants::{GUARDS_FILE, RUNS_FILE, WRITER_GUARDS_FILE};
use crate::steps::main::guard_outcome::guard_outcome;
use crate::steps::models::{GuardOutcome, GuardRow, Mutation, ProofRun, WarehouseRun};

/// Writes the writer's and each mutation's guard outcomes from their runs of the guard rows.
pub(crate) fn guard_outcomes(dir: &Path, run: &ProofRun) -> Result<(), String> {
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
    Ok(())
}

/// The hash of each DuckDB version's file `duckdb-<version>.<suffix>`.
pub(crate) fn duckdb_hashes(
    dir: &Path,
    versions: &[String],
    suffix: &str,
) -> Result<BTreeMap<String, String>, String> {
    let mut hashes: BTreeMap<String, String> = BTreeMap::new();
    for version in versions {
        hashes.insert(
            version.clone(),
            file_sha256(dir, &format!("duckdb-{version}.{suffix}"))?,
        );
    }
    Ok(hashes)
}

/// File `name`'s hash when the step has guards, else nothing.
pub(crate) fn hashed(guarded: bool, dir: &Path, name: &str) -> Result<String, String> {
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

/// The queries the warehouse ran, from [`RUNS_FILE`] when the runner wrote it; refuses a run the warehouse answered from a cache.
pub(crate) fn warehouse_runs(dir: &Path) -> Result<Vec<WarehouseRun>, String> {
    if !dir.join(RUNS_FILE).exists() {
        return Ok(Vec::new());
    }
    let runs: Vec<WarehouseRun> = json_lines(dir, RUNS_FILE)?;
    for run in &runs {
        if run.id_sha256.is_empty() {
            return Err(format!("{RUNS_FILE}: {} names no run", run.query));
        }
        if run.cached == Some(true) {
            return Err(format!(
                "{RUNS_FILE}: the warehouse answered {} from its cache",
                run.query
            ));
        }
    }
    Ok(runs)
}

/// Each mutation of `run` with the hashes of its lowering, its results and, for a step with guards, its guard outcomes.
pub(crate) fn mutation_hashes(dir: &Path, run: &ProofRun) -> Result<Vec<Mutation>, String> {
    let guarded = !run.guards.is_empty();
    run.mutations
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
        .collect::<Result<_, String>>()
}

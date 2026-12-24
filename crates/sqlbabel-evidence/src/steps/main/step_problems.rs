//! `step_problems`: what keeps registered steps from being proven or refused for every writer.

use std::collections::BTreeSet;
use std::path::Path;

use crate::steps::_helpers::hashes::text_sha256;
use crate::steps::_helpers::proven::proven;
use crate::steps::_helpers::refused::refused;
use crate::steps::models::StepLowering;

/// What keeps each of `steps` from being proven or refused by name for each of `writers` in the evidence checkout `evidence`: a step neither proven nor refused, both, a proof that fails its check or proves other than what `lowering(writer, step)` gives now (the writer's lowering, its settings and the step's DuckDB lowering), or a proof or refusal of a step not registered.
pub fn step_problems(
    evidence: &Path,
    (steps, writers): (&[&str], &[&str]),
    lowering: fn(&str, &str) -> Option<StepLowering>,
) -> Vec<String> {
    let registered: BTreeSet<&str> = steps.iter().copied().collect();
    let mut problems: Vec<String> = Vec::new();
    for writer in writers {
        let dir = evidence.join("steps").join(writer);
        let refusals = match refused(&dir) {
            Ok(refusals) => refusals,
            Err(error) => {
                problems.push(format!("{writer}: {error}"));
                continue;
            }
        };
        let proofs = proof_dirs(&dir);
        let stale = refusals.keys().chain(&proofs).map(String::as_str);
        problems.extend(
            stale
                .filter(|step| !registered.contains(step))
                .map(|step| format!("{writer}: {step} is not a registered step")),
        );
        problems.extend(steps.iter().filter_map(|step| {
            step_problem(
                &dir,
                (step, writer, lowering(writer, step)),
                (refusals.contains_key(*step), proofs.contains(*step)),
            )
        }));
    }
    problems
}

/// What keeps `step` from being proven or refused for `writer`, whose lowering of it is now `current`, given whether the writer refuses it and has a proof directory for it in `dir`.
fn step_problem(
    dir: &Path,
    (step, writer, current): (&str, &str, Option<StepLowering>),
    (is_refused, has_proof): (bool, bool),
) -> Option<String> {
    match (is_refused, has_proof) {
        (true, true) => Some(format!("{writer}: {step} is both proven and refused")),
        (true, false) => {
            current.map(|_| format!("{writer}: {step} is refused, but the writer lowers it"))
        }
        (false, true) => match (proven(&dir.join(step), (step, writer)), current) {
            (Err(error), _) => Some(format!("{writer}: {step}: {error}")),
            (Ok(_), None) => Some(format!(
                "{writer}: {step} is proven, but the writer has no lowering of it"
            )),
            (Ok(receipt), Some(current)) => {
                if receipt.lowering_sha256 != text_sha256(&current.writer) {
                    Some(format!(
                        "{writer}: {step}'s proof is of a lowering other than the writer's current one"
                    ))
                } else if receipt.settings != current.settings {
                    Some(format!(
                        "{writer}: {step}'s proof ran under settings other than the writer's current ones"
                    ))
                } else if receipt.guards != current.guards {
                    Some(format!(
                        "{writer}: {step}'s proof ran guards other than the step's current ones"
                    ))
                } else if receipt.duckdb_lowering_sha256 != text_sha256(&current.duckdb) {
                    Some(format!(
                        "{writer}: {step}'s proof is of a DuckDB lowering other than the step's current one"
                    ))
                } else {
                    None
                }
            }
        },
        (false, false) => Some(format!("{writer}: {step} is neither proven nor refused")),
    }
}

/// The step ids with a proof directory in the writer's directory `dir`.
fn proof_dirs(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

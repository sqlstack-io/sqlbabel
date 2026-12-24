//! `step_problems`: what keeps registered steps from being proven or refused for every writer.

use std::collections::BTreeSet;
use std::path::Path;

use crate::steps::_helpers::proven::proven;
use crate::steps::_helpers::refused::refused;

/// What keeps each of `steps` from being proven or refused by name for each of `writers` in the evidence checkout `evidence`: a step neither proven nor refused, both, a proof that fails its check, or a proof or refusal of a step not registered.
pub fn step_problems(evidence: &Path, (steps, writers): (&[&str], &[&str])) -> Vec<String> {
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
                (step, writer),
                (refusals.contains_key(*step), proofs.contains(*step)),
            )
        }));
    }
    problems
}

/// What keeps `step` from being proven or refused for `writer`, given whether the writer refuses it and has a proof directory for it in `dir`.
fn step_problem(
    dir: &Path,
    (step, writer): (&str, &str),
    (is_refused, has_proof): (bool, bool),
) -> Option<String> {
    match (is_refused, has_proof) {
        (true, true) => Some(format!("{writer}: {step} is both proven and refused")),
        (true, false) => None,
        (false, true) => match proven(&dir.join(step), (step, writer)) {
            Ok(_) => None,
            Err(error) => Some(format!("{writer}: {step}: {error}")),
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

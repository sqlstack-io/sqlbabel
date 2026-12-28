//! `step_problems`: what keeps registered steps from being proven or refused for every writer.

use std::collections::BTreeSet;
use std::path::Path;

use crate::steps::_helpers::problems::{proof_dirs, step_problem, typed_problems};
use crate::steps::_helpers::refused::refused;
use crate::steps::models::{CurrentSteps, StepLowering};

/// What keeps each of `steps` from being proven or refused by name for each of `writers` in the evidence checkout `evidence`, against what `current` gives now.
pub fn step_problems(
    evidence: &Path,
    (steps, writers): (&[&str], &[&str]),
    current: &CurrentSteps<impl Fn(&str, &str) -> Option<StepLowering>>,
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
        for step in steps {
            let state = (refusals.contains_key(*step), proofs.contains(*step));
            match (current.classes)(writer, step) {
                Err(error) => problems.push(format!("{writer}: {step}: {error}")),
                Ok(Some(classes)) => {
                    problems.extend(typed_problems(
                        &dir.join(step),
                        (step, writer),
                        (&classes, &(current.listed)(writer, step)),
                        state,
                    ));
                }
                Ok(None) => problems.extend(step_problem(
                    &dir,
                    (step, writer, (current.lowering)(writer, step)),
                    state,
                )),
            }
        }
    }
    problems
}

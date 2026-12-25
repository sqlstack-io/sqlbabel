//! `step_problems`: what keeps registered steps from being proven or refused for every writer.

use std::collections::BTreeSet;
use std::path::Path;

use crate::steps::_helpers::classes::{class_dir, member_dir, members_sha256};
use crate::steps::_helpers::hashes::text_sha256;
use crate::steps::_helpers::proven::proven;
use crate::steps::_helpers::refused::refused;
use crate::steps::constants::SITES_FILE;
use crate::steps::models::{ClassMember, ClassSite, StepClass, StepLowering};

/// What the steps' and writers' lowerings give now, which every proof must match.
pub struct CurrentSteps {
    /// A writer's lowering of a step of fixed types, or `None` when it has none.
    pub lowering: fn(&str, &str) -> Option<StepLowering>,
    /// A writer's type classes of a typed step, or `None` for a step of fixed types; empty when the writer lowers no tuple of it.
    pub classes: fn(&str, &str) -> Result<Option<Vec<StepClass>>, String>,
}

/// What keeps each of `steps` from being proven or refused by name for each of `writers` in the evidence checkout `evidence`: a step neither proven nor refused, both, a proof that fails its check or proves other than what `current` gives now (the writer's lowering, its settings and the step's DuckDB lowering), or a proof or refusal of a step not registered.
///
/// A typed step's proof directory holds one directory per proven type class, named by its key's hash, and in it one proof per member of the class; every class directory must be a current class with every member proven, and every line of its [`SITES_FILE`] must name a tuple of the proven class it names. Classes without a directory are not proven, so no site of them is credited.
pub fn step_problems(
    evidence: &Path,
    (steps, writers): (&[&str], &[&str]),
    current: &CurrentSteps,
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
                        &classes,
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
            (Ok(receipt), Some(current)) => lowering_problem(&receipt, &current)
                .map(|problem| format!("{writer}: {step}'s proof {problem}")),
        },
        (false, false) => Some(format!("{writer}: {step} is neither proven nor refused")),
    }
}

/// How the proof `receipt` differs from what it must have proven now, `current`, if it does.
fn lowering_problem(
    receipt: &crate::steps::models::StepReceipt,
    current: &StepLowering,
) -> Option<&'static str> {
    if receipt.lowering_sha256 != text_sha256(&current.writer) {
        Some("is of a lowering other than the writer's current one")
    } else if receipt.settings != current.settings {
        Some("ran under settings other than the writer's current ones")
    } else if receipt.guards != current.guards {
        Some("ran guards other than the step's current ones")
    } else if receipt.duckdb_lowering_sha256 != text_sha256(&current.duckdb) {
        Some("is of a DuckDB lowering other than the step's current one")
    } else {
        None
    }
}

/// What keeps typed `step` from being proven or refused for `writer`, whose type classes are now `classes`, in its proof directory `dir`.
fn typed_problems(
    dir: &Path,
    (step, writer): (&str, &str),
    classes: &[StepClass],
    (is_refused, has_proof): (bool, bool),
) -> Vec<String> {
    match (is_refused, has_proof) {
        (true, true) => return vec![format!("{writer}: {step} is both proven and refused")],
        (true, false) if classes.is_empty() => return Vec::new(),
        (true, false) => {
            return vec![format!(
                "{writer}: {step} is refused, but the writer lowers it"
            )];
        }
        (false, false) => {
            return vec![format!("{writer}: {step} is neither proven nor refused")];
        }
        (false, true) => {}
    }
    let mut problems: Vec<String> = Vec::new();
    let named = |class: &StepClass| class_dir(&class.key_sha256);
    let present = proof_dirs(dir);
    for name in &present {
        let Some(class) = classes.iter().find(|class| named(class) == *name) else {
            problems.push(format!(
                "{writer}: {step}: class {name} is not one of the step's current classes"
            ));
            continue;
        };
        problems.extend(
            class_problems(&dir.join(name), (step, writer), class)
                .into_iter()
                .map(|problem| format!("{writer}: {step}: class {name}: {problem}")),
        );
    }
    let text = std::fs::read_to_string(dir.join(SITES_FILE)).unwrap_or_default();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let site: ClassSite = match serde_json::from_str(line) {
            Ok(site) => site,
            Err(error) => {
                problems.push(format!("{writer}: {step}: {SITES_FILE}: {error}"));
                continue;
            }
        };
        let holder = classes
            .iter()
            .find(|class| class.sites.contains(&site.types));
        match holder.map(named) {
            Some(name) if name == site.class && present.contains(&name) => {}
            Some(name) if name == site.class => problems.push(format!(
                "{writer}: {step}: {SITES_FILE} names class {name}, which is not proven"
            )),
            _ => problems.push(format!(
                "{writer}: {step}: {SITES_FILE} puts {} in class {}, not its current one",
                site.types, site.class
            )),
        }
    }
    problems
}

/// What keeps the class directory `dir` from proving `class` of `step` for `writer`: a member without a proof, a proof that fails its check or proves another lowering or member, or a directory of no member.
fn class_problems(dir: &Path, (step, writer): (&str, &str), class: &StepClass) -> Vec<String> {
    let members: Vec<Vec<(u8, u8)>> = class
        .members
        .iter()
        .map(|(types, _)| types.clone())
        .collect();
    let expected_members = members_sha256(&members);
    let names: BTreeSet<String> = members.iter().map(|types| member_dir(types)).collect();
    let mut problems: Vec<String> = proof_dirs(dir)
        .difference(&names)
        .map(|name| format!("{name} is not a member of the class"))
        .collect();
    for (types, current) in &class.members {
        let name = member_dir(types);
        let member = ClassMember {
            types: types.clone(),
            key_sha256: class.key_sha256.clone(),
            members_sha256: expected_members.clone(),
        };
        let problem = match proven(&dir.join(&name), (step, writer)) {
            Err(error) => Some(error),
            Ok(receipt) if receipt.class.as_ref() != Some(&member) => {
                Some("its receipt names another member or class".to_owned())
            }
            Ok(receipt) => {
                lowering_problem(&receipt, current).map(|problem| format!("its proof {problem}"))
            }
        };
        problems.extend(problem.map(|problem| format!("member {name}: {problem}")));
    }
    problems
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

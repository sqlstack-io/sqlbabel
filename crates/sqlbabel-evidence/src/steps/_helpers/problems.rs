//! The checks behind `step_problems`: one step's proof or refusal, a typed step's classes and members, and the proof directories.

use std::collections::BTreeSet;
use std::path::Path;

use crate::steps::_helpers::classes::{class_dir, member_dir, members_sha256};
use crate::steps::_helpers::hashes::text_sha256;
use crate::steps::_helpers::proven::proven;
use crate::steps::constants::SITES_FILE;
use crate::steps::main::proof_directory::proof_directory;
use crate::steps::models::{ClassMember, ClassSite, StepClass, StepLowering, StepReceipt};

/// What keeps `step` from being proven or refused for `writer`, whose lowering of it is now `current`, given whether the writer refuses it and has a proof directory for it in `dir`.
pub(crate) fn step_problem(
    dir: &Path,
    (step, writer, current): (&str, &str, Option<StepLowering>),
    (is_refused, has_proof): (bool, bool),
) -> Option<String> {
    match (is_refused, has_proof) {
        (true, true) => Some(format!("{writer}: {step} is both proven and refused")),
        (true, false) => {
            current.map(|_| format!("{writer}: {step} is refused, but the writer lowers it"))
        }
        (false, true) => match (
            proof_directory(&dir.join(step), step, writer)
                .and_then(|path| proven(&path, (step, writer))),
            current,
        ) {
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
fn lowering_problem(receipt: &StepReceipt, current: &StepLowering) -> Option<&'static str> {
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

/// What keeps typed `step` from being proven or refused for `writer`, whose type classes are now `classes` and which lists the classes in `listed` as proven, in its proof directory `dir`.
pub(crate) fn typed_problems(
    dir: &Path,
    (step, writer): (&str, &str),
    (classes, listed): (&[StepClass], &[String]),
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
    for name in present.iter().filter(|name| !listed.contains(name)) {
        problems.push(format!(
            "{writer}: {step}: class {name} has a proof directory the writer does not list"
        ));
    }
    for name in listed.iter().filter(|name| !present.contains(*name)) {
        problems.push(format!(
            "{writer}: {step}: the writer lists class {name}, which has no proof"
        ));
    }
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
    let text = match std::fs::read_to_string(dir.join(SITES_FILE)) {
        Ok(text) => text,
        Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound) => String::new(),
        Err(error) => {
            problems.push(format!("{writer}: {step}: {SITES_FILE}: {error}"));
            String::new()
        }
    };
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
        let problem = match proof_directory(&dir.join(&name), step, writer)
            .and_then(|path| proven(&path, (step, writer)))
        {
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
pub(crate) fn proof_dirs(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

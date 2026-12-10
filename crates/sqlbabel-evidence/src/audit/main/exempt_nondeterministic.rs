//! Exempting the cases a list names as nondeterministic.

use std::collections::BTreeSet;
use std::path::Path;

use sqlbabel_compare::comparison::models::RowOrder;

use crate::audit::_helpers::nondeterministic::{SetAside, listed_cases, set_aside};
use crate::audit::models::{AuditEntry, AuditOutcome};
use crate::cases::models::LoadedCase;
use crate::errors::EvidenceError;

/// `entries` with each listed case exempt when its recordings differ only in its columns' values.
pub fn exempt_nondeterministic(
    mut entries: Vec<AuditEntry>,
    cases: &[LoadedCase],
    recordings: (&Path, &Path),
    list: &Path,
) -> Result<Vec<AuditEntry>, EvidenceError> {
    let listed = listed_cases(list)?;
    let audited: BTreeSet<&str> = entries
        .iter()
        .filter_map(|entry| entry.reference.as_deref())
        .collect();
    let mut problems: Vec<String> = listed
        .keys()
        .filter(|reference| !audited.contains(reference.as_str()))
        .map(|reference| {
            format!(
                "{} lists {reference}, which has no re-recording",
                list.display()
            )
        })
        .collect();
    for entry in &mut entries {
        let Some(case) = entry
            .reference
            .as_ref()
            .and_then(|reference| listed.get(reference))
        else {
            continue;
        };
        let detail = match &entry.outcome {
            AuditOutcome::Matched => "matched this time".to_owned(),
            AuditOutcome::Differed { detail } => detail.clone(),
            AuditOutcome::Exempt { .. } | AuditOutcome::Invalid { .. } => continue,
        };
        let order = cases
            .iter()
            .find(|loaded| loaded.hash == entry.hash)
            .map_or(RowOrder::Ordered, |loaded| loaded.order);
        entry.outcome = match set_aside(recordings, &entry.hash, order, &case.columns) {
            SetAside::Same => AuditOutcome::Exempt {
                reason: case.reason.clone(),
                detail,
            },
            SetAside::Differs(detail) => AuditOutcome::Differed { detail },
            SetAside::Misnamed(problem) => {
                problems.push(format!(
                    "{} lists {}: {problem}",
                    list.display(),
                    case.reference
                ));
                continue;
            }
        };
    }
    match problems.is_empty() {
        true => Ok(entries),
        false => Err(EvidenceError::InvalidCases(problems)),
    }
}

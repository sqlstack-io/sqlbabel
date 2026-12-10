//! Exempting the cases a list names as nondeterministic.

use std::collections::BTreeSet;
use std::path::Path;

use crate::audit::_helpers::nondeterministic::listed_reasons;
use crate::audit::models::{AuditEntry, AuditOutcome};
use crate::errors::EvidenceError;

/// `entries` with every case `list` names exempt, never matched; fails on a listed case not re-recorded.
pub fn exempt_nondeterministic(
    mut entries: Vec<AuditEntry>,
    list: &Path,
) -> Result<Vec<AuditEntry>, EvidenceError> {
    let reasons = listed_reasons(list)?;
    let audited: BTreeSet<&str> = entries
        .iter()
        .filter_map(|entry| entry.reference.as_deref())
        .collect();
    let unaudited: Vec<String> = reasons
        .keys()
        .filter(|reference| !audited.contains(reference.as_str()))
        .map(|reference| {
            format!(
                "{} lists {reference}, which has no re-recording",
                list.display()
            )
        })
        .collect();
    if !unaudited.is_empty() {
        return Err(EvidenceError::InvalidCases(unaudited));
    }
    for entry in &mut entries {
        let reason = entry
            .reference
            .as_ref()
            .and_then(|reference| reasons.get(reference));
        let detail = match &entry.outcome {
            AuditOutcome::Matched => "matched this time".to_owned(),
            AuditOutcome::Differed { detail } => detail.clone(),
            AuditOutcome::Exempt { .. } | AuditOutcome::Invalid { .. } => continue,
        };
        if let Some(reason) = reason {
            entry.outcome = AuditOutcome::Exempt {
                reason: reason.clone(),
                detail,
            };
        }
    }
    Ok(entries)
}

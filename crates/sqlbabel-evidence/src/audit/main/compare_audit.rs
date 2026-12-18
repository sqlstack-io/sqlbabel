//! `compare_audit`: fresh recordings against the stored results of the same cases.

use sqlbabel_policy::policy::models::EvidenceDialect;
use std::collections::BTreeMap;
use std::path::Path;

use crate::audit::_helpers::outcomes::audit_entry;
use crate::audit::constants::EFFECT_RECEIPT_SUFFIX;
use crate::audit::models::AuditEntry;
use crate::cases::models::LoadedCase;
use crate::errors::EvidenceError;
use crate::results::main::recorded_hashes::recorded_hashes;

/// One entry per fresh result in `fresh`, compared with the stored result in `stored`; an effect case's receipt, `<hash>.effect.json`, is read with its result.
pub fn compare_audit(
    cases: &[LoadedCase],
    stored: &Path,
    fresh: &Path,
    unordered_probes: &BTreeMap<String, EvidenceDialect>,
) -> Result<Vec<AuditEntry>, EvidenceError> {
    let mut entries: Vec<AuditEntry> = Vec::new();
    for hash in recorded_hashes(fresh)?
        .into_iter()
        .filter(|hash| !hash.ends_with(EFFECT_RECEIPT_SUFFIX))
    {
        let unordered = unordered_probes.get(&hash).copied();
        entries.push(audit_entry(cases, (stored, fresh), hash, unordered));
    }
    Ok(entries)
}

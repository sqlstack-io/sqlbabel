//! Reading a list of nondeterministic cases.

use std::collections::BTreeMap;
use std::path::Path;

use crate::audit::models::NondeterministicList;
use crate::errors::EvidenceError;

/// Each case `list` names, with its reason; fails when the list does not parse or names a case twice.
pub(crate) fn listed_reasons(list: &Path) -> Result<BTreeMap<String, String>, EvidenceError> {
    let text = std::fs::read_to_string(list)
        .map_err(|error| EvidenceError::Io(format!("{}: {error}", list.display())))?;
    let parsed: NondeterministicList = toml::from_str(&text).map_err(|error| {
        EvidenceError::InvalidCases(vec![format!("{}: {error}", list.display())])
    })?;
    let mut reasons: BTreeMap<String, String> = BTreeMap::new();
    let mut twice: Vec<String> = Vec::new();
    for case in parsed.case {
        if reasons.contains_key(&case.reference) {
            twice.push(format!("{} lists {} twice", list.display(), case.reference));
        }
        reasons.insert(case.reference, case.reason);
    }
    match twice.is_empty() {
        true => Ok(reasons),
        false => Err(EvidenceError::InvalidCases(twice)),
    }
}

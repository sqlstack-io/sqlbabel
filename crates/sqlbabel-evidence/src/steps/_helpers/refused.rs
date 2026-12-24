//! `refused`: the steps a writer refuses by name.

use std::collections::BTreeMap;
use std::path::Path;

use crate::steps::constants::REFUSALS_FILE;
use crate::steps::models::StepRefusals;

/// Each step the writer whose proofs are in `dir` refuses, with its reason; none without a refusals file. Refuses a step named twice.
pub(crate) fn refused(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    let path = dir.join(REFUSALS_FILE);
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let text =
        std::fs::read_to_string(&path).map_err(|error| format!("{REFUSALS_FILE}: {error}"))?;
    let refusals: StepRefusals =
        toml::from_str(&text).map_err(|error| format!("{REFUSALS_FILE}: {error}"))?;
    let count = refusals.refusal.len();
    let named: BTreeMap<String, String> = refusals
        .refusal
        .into_iter()
        .map(|r| (r.step, r.reason))
        .collect();
    if named.len() != count {
        return Err(format!("{REFUSALS_FILE} names a step twice"));
    }
    Ok(named)
}

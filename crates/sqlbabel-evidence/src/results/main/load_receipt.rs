//! `load_receipt`: an effect case's receipt and each probe's rows, checked against the receipt's hashes.

use std::path::Path;

use sqlbabel_compare::comparison::models::RecordedResult;

use crate::dialects::main::evidence_profile::evidence_profile;
use crate::errors::EvidenceError;
use crate::results::_helpers::reading::{read_arrow, recorded_result, sha256_hex};
use crate::results::models::{
    EffectReceipt, LoadedReceipt, ProbeRows, RecordedOutcome, ResultMetadata,
};

/// The receipt beside the effect outcome `metadata` in `directory`, with each probe's rows before and after the statements and the rows each statement returned, where it records them.
pub fn load_receipt(
    directory: &Path,
    metadata: &ResultMetadata,
) -> Result<LoadedReceipt, EvidenceError> {
    let hash = &metadata.case_hash;
    let invalid = |reason: String| EvidenceError::InvalidResult(format!("{hash}: {reason}"));
    let text = std::fs::read_to_string(directory.join(format!("{hash}.effect.json")))
        .map_err(|error| invalid(format!("cannot read the effect receipt: {error}")))?;
    let receipt: EffectReceipt = serde_json::from_str(&text)
        .map_err(|error| invalid(format!("the effect receipt does not parse: {error}")))?;
    if receipt.case_hash != *hash {
        return Err(invalid(format!(
            "the effect receipt names case {}",
            receipt.case_hash
        )));
    }
    let read = |name: String, rows: &ProbeRows| {
        let bytes = std::fs::read(directory.join(&name))
            .map_err(|error| invalid(format!("cannot read {name}: {error}")))?;
        if sha256_hex(&bytes) != rows.arrow_sha256 {
            return Err(invalid(format!(
                "{name} does not match the hash in the receipt"
            )));
        }
        let probed = ResultMetadata {
            outcome: RecordedOutcome::Rows,
            columns: rows.columns.clone(),
            row_count: Some(rows.row_count),
            arrow_sha256: Some(rows.arrow_sha256.clone()),
            ..metadata.clone()
        };
        let batches = read_arrow(hash, bytes)?;
        let profile = evidence_profile(metadata.source_dialect).map_err(invalid)?;
        match profile.recorded_result(&probed, &batches) {
            Some(stored) => stored,
            None => recorded_result(hash, &probed.columns, probed.row_count, batches),
        }
    };
    let mut probes: Vec<(RecordedResult, RecordedResult)> = Vec::new();
    for (index, probe) in receipt.probes.iter().enumerate() {
        probes.push((
            read(format!("{hash}.p{index}.before.arrow"), &probe.before)?,
            read(format!("{hash}.p{index}.after.arrow"), &probe.after)?,
        ));
    }
    let mut returned: Vec<Option<RecordedResult>> = Vec::new();
    for (index, outcome) in receipt.outcomes.iter().enumerate() {
        returned.push(match &outcome.returned {
            Some(rows) => Some(read(format!("{hash}.s{index}.arrow"), rows)?),
            None => None,
        });
    }
    Ok(LoadedReceipt {
        receipt,
        probes,
        returned,
    })
}

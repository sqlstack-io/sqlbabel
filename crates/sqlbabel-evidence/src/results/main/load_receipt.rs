//! `load_receipt`: an effect case's receipt and each probe's rows, checked against the receipt's hashes.

use std::path::Path;

use sqlbabel_compare::comparison::models::RecordedResult;

use crate::dialects::main::evidence_profile::evidence_profile;
use crate::errors::EvidenceError;
use crate::results::_helpers::reading::{read_arrow, recorded_result, sha256_hex};
use crate::results::models::{
    EffectReceipt, LoadedReceipt, ProbeRows, RecordedOutcome, ResultMetadata,
};

/// The receipt beside the effect outcome `metadata` in `directory`, with each probe's rows before and after the statements.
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
    let mut probes: Vec<(RecordedResult, RecordedResult)> = Vec::new();
    for (index, probe) in receipt.probes.iter().enumerate() {
        let read = |phase: &str, rows: &ProbeRows| {
            let name = format!("{hash}.p{index}.{phase}.arrow");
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
        probes.push((read("before", &probe.before)?, read("after", &probe.after)?));
    }
    Ok(LoadedReceipt { receipt, probes })
}

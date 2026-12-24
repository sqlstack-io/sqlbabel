//! `proven`: a step proof's receipt, once its files and rules check.

use std::path::Path;

use crate::steps::_helpers::guards::guards_hold;
use crate::steps::_helpers::hashes::receipt_sha256;
use crate::steps::_helpers::rules::{files_hold, proof_holds};
use crate::steps::constants::{RECEIPT_FILE, RECEIPT_FORMAT};
use crate::steps::models::StepReceipt;

/// The receipt in `dir`, the proof of `step` for `writer`, once its own hash, every file's hash and the proof's rules check.
pub(crate) fn proven(dir: &Path, (step, writer): (&str, &str)) -> Result<StepReceipt, String> {
    let text = std::fs::read_to_string(dir.join(RECEIPT_FILE))
        .map_err(|error| format!("{RECEIPT_FILE}: {error}"))?;
    let receipt: StepReceipt =
        serde_json::from_str(&text).map_err(|error| format!("{RECEIPT_FILE}: {error}"))?;
    if receipt.format != RECEIPT_FORMAT || receipt.step != step || receipt.writer != writer {
        return Err(format!(
            "{RECEIPT_FILE} is not a {RECEIPT_FORMAT} proof of {step} for {writer}"
        ));
    }
    if receipt_sha256(&receipt)? != receipt.receipt_sha256 {
        return Err(format!("{RECEIPT_FILE} does not have the hash it records"));
    }
    files_hold(dir, &receipt)?;
    proof_holds(&receipt)?;
    guards_hold(dir, &receipt)?;
    Ok(receipt)
}

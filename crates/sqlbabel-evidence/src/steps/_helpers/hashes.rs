//! The SHA-256 of a proof's files and of its receipt.

use std::path::Path;

use sha2::{Digest, Sha256};

use crate::steps::models::StepReceipt;

/// The hex SHA-256 of file `name` in the proof directory `dir`.
pub(crate) fn file_sha256(dir: &Path, name: &str) -> Result<String, String> {
    if name.contains(['/', '\\']) || name.starts_with('.') {
        return Err(format!("proof file `{name}` is outside its directory"));
    }
    let bytes = std::fs::read(dir.join(name)).map_err(|error| format!("{name}: {error}"))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

/// The hex SHA-256 of `text`'s UTF-8 bytes, as a lowering file holding it hashes.
pub(crate) fn text_sha256(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

/// The hex SHA-256 of `receipt` written without its own hash.
pub(crate) fn receipt_sha256(receipt: &StepReceipt) -> Result<String, String> {
    let unhashed = StepReceipt {
        receipt_sha256: String::new(),
        ..receipt.clone()
    };
    let text = serde_json::to_string(&unhashed).map_err(|error| error.to_string())?;
    Ok(format!("{:x}", Sha256::digest(text.as_bytes())))
}

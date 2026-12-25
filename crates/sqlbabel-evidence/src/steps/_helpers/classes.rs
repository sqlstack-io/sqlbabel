//! Naming a typed step's type classes and their members in its proof directory.

use sha2::{Digest, Sha256};

use crate::steps::constants::CLASS_DIR_DIGITS;

/// The directory of the class whose key hashes to `key_sha256`: its first [`CLASS_DIR_DIGITS`] hex digits.
pub(crate) fn class_dir(key_sha256: &str) -> String {
    key_sha256.chars().take(CLASS_DIR_DIGITS).collect()
}

/// The directory of the member of `types`, each operand's `(precision, scale)` and then the result's: the operands as `38_2-10_0`.
pub(crate) fn member_dir(types: &[(u8, u8)]) -> String {
    let operands = &types[..types.len().saturating_sub(1)];
    operands
        .iter()
        .map(|(precision, scale)| format!("{precision}_{scale}"))
        .collect::<Vec<_>>()
        .join("-")
}

/// The SHA-256 of a class's sorted `members`, as [`serde_json::to_string`] writes them.
pub(crate) fn members_sha256(members: &[Vec<(u8, u8)>]) -> String {
    let text = serde_json::to_string(members).unwrap_or_default();
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

//! `class_dir`: the proof directory of the type class one typed step site falls in.

use sha2::{Digest, Sha256};
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::_helpers::proofs::classes::class_key;
use crate::steps::constants::CLASS_DIR_DIGITS;
use crate::steps::models::{Step, WidthThresholds};

/// The directory, under the step's proofs for a writer, of the class of operand `types` of NUMBER step `step` that the writer lowers to `writer` and whose storage changes at `widths`: the first [`CLASS_DIR_DIGITS`] hex digits of the SHA-256 of the class key. `None` when the step's DuckDB lowering refuses `types`.
pub fn class_dir(
    step: &Step,
    types: &[SnowflakeType],
    writer: &str,
    widths: &WidthThresholds,
) -> Option<String> {
    let key = class_key(step, types, writer, widths)?;
    let digest = format!("{:x}", Sha256::digest(key.as_bytes()));
    Some(digest.chars().take(CLASS_DIR_DIGITS).collect())
}

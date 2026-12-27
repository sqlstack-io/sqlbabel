//! The coordinate a regression mean tests only for NULL.

use crate::steps::_helpers::catalogue::numbers::NUMBER_TO_FLOAT;
use crate::steps::_helpers::sites::marking::{closed, opened};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

/// Preserve the writer's typed FLOAT operand where the reader omits a nullness-preserving cast under IS NOT NULL.
pub fn marked_partner(sql: &str, ty: SnowflakeType, log: &ProvenanceLog) -> Result<String, String> {
    if ty == SnowflakeType::Float {
        return Ok(sql.to_owned());
    }
    let (site, args) = opened(&NUMBER_TO_FLOAT, &[sql], &[ty], log)?;
    Ok(closed(site, &args[0], log))
}

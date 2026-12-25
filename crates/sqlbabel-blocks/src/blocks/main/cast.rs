//! `cast`: `CAST(sql AS <duckdb type>)`.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::blocks::_helpers::numbers::widened_operand;
use crate::blocks::_helpers::types_map::duckdb_type;
use crate::blocks::constants::CAST;

/// `CAST(sql AS <duckdb type>)`, casting a literal already cast to a narrower DECIMAL only once.
pub fn cast(sql: &str, data_type: SnowflakeType, log: &ProvenanceLog) -> Result<String, String> {
    log.building_block(CAST);
    let sql = match data_type {
        SnowflakeType::Number { precision, scale } => {
            widened_operand(sql, precision, scale).unwrap_or_else(|| sql.to_owned())
        }
        _ => sql.to_owned(),
    };
    Ok(format!("CAST({sql} AS {})", duckdb_type(data_type, log)?))
}

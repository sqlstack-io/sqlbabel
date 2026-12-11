//! `json_decimal`: a NUMBER with a scale put in a VARIANT, as the JSON number Snowflake writes.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::semi_structured::_helpers::guards::bound;
use crate::semi_structured::constants::JSON_DECIMAL;
use crate::semi_structured::main::json_guarded::json_guarded;
use crate::semi_structured::models::JsonCheck;

/// A DECIMAL as JSON, trailing fraction zeros dropped and a leading zero kept; guarded as parsed.
pub fn json_decimal(sql: &str, (precision, scale): (u8, u8), log: &ProvenanceLog) -> String {
    log.building_block(JSON_DECIMAL);
    let value = match precision == scale {
        true => format!("CAST({sql} AS DECIMAL({},{scale}))", precision + 1),
        false => sql.to_owned(),
    };
    let text = bound(
        &value,
        "d",
        "(CASE WHEN d = trunc(d) THEN CAST(CAST(trunc(d) AS DECIMAL(38,0)) AS VARCHAR) \
         ELSE rtrim(CAST(d AS VARCHAR), '0') END)",
    );
    json_guarded(&text, false, JsonCheck::Snowflake(None), log)
}

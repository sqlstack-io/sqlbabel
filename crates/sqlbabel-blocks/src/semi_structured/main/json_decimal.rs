//! `json_decimal`: a NUMBER with a scale put in a VARIANT, as the JSON number Snowflake writes.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::semi_structured::_helpers::guards::bound;
use crate::semi_structured::constants::JSON_DECIMAL;
use crate::semi_structured::main::json_guarded::json_guarded;

/// Trailing fraction zeros dropped and a whole value without a point, as JSON; guarded as parsed.
/// `sql` is a DECIMAL(precision, scale). DuckDB writes a DECIMAL(p,p) without the leading zero
/// (`.50`), so such a value is first widened by one whole digit; the caller refuses one of 38 digits.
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
    json_guarded(&text, false, None, log)
}

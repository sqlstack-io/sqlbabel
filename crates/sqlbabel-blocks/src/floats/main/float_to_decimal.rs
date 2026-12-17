//! `float_to_decimal`: a FLOAT rounded exactly to a NUMBER with a fraction.

use sqlbabel_diagnostics::failures::constants::NUMBER_OUT_OF_RANGE;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;

use crate::blocks::constants::NUMBER_RANGE_MESSAGE;
use crate::blocks::main::column_type::column_type;
use crate::floats::_helpers::values::bound;
use crate::floats::constants::{
    EXACT_DECIMAL_SCALE, EXACT_DOUBLE_INTEGER, FLOAT_DECIMAL_DIGITS, FLOAT_DECIMAL_SCALES,
    FLOAT_DECIMAL_UNITS_LIMIT, FLOAT_TO_DECIMAL, SIGNIFICAND_SHIFT, VANISHING_DOUBLE,
};
use crate::raises::main::raised::raised;

/// The double's exact value rounded half away from zero at the scale; NaN or overflow raise 100046.
pub fn float_to_decimal(
    value: &str,
    result: SnowflakeType,
    log: &ProvenanceLog,
) -> Result<String, String> {
    log.building_block(FLOAT_TO_DECIMAL);
    let SnowflakeType::Number { precision, scale } = result else {
        return Err(format!(
            "float_to_decimal needs a NUMBER target, not {result}"
        ));
    };
    if scale != EXACT_DECIMAL_SCALE && !FLOAT_DECIMAL_SCALES.contains(&scale) {
        return Err(format!(
            "a FLOAT rounded to scale {scale}, which no recording shows"
        ));
    }
    let target = column_type(result, log)?;
    let sql = "f";
    let magnitude = format!("abs({sql})");
    let unit = 10_u128.pow(u32::from(scale));
    let limit = 10_u128.pow(u32::from(precision));
    let shift = format!("({SIGNIFICAND_SHIFT} - CAST(floor(log2({magnitude})) AS INTEGER))");
    let significand = format!("CAST({magnitude} * pow(2.0, {shift}) AS HUGEINT)");
    let units = format!(
        "(CASE WHEN {magnitude} >= {EXACT_DOUBLE_INTEGER} \
         THEN CAST({magnitude} AS HUGEINT) * CAST({unit} AS HUGEINT) \
         WHEN {magnitude} < {VANISHING_DOUBLE} THEN CAST(0 AS HUGEINT) \
         ELSE (2 * {significand} * CAST({unit} AS HUGEINT) + (CAST(1 AS HUGEINT) << {shift})) \
         // (CAST(1 AS HUGEINT) << ({shift} + 1)) END)"
    );
    let overflow = raised(&tagged_message(NUMBER_OUT_OF_RANGE, NUMBER_RANGE_MESSAGE));
    let unproven = raised(&format!(
        "{FLOAT_DECIMAL_DIGITS}: a FLOAT rounded to more significant digits than recordings show"
    ));
    let exact = if scale == EXACT_DECIMAL_SCALE {
        let factor = 1_u64 << scale;
        let error = raised(&format!(
            "{FLOAT_DECIMAL_DIGITS}: unverified FLOAT rounding at scale {scale}"
        ));
        format!("WHEN {sql} * {factor} <> trunc({sql} * {factor}) THEN {error} ")
    } else {
        String::new()
    };
    let body = format!(
        "(CASE WHEN {sql} IS NULL THEN NULL \
         WHEN isnan({sql}) OR isinf({sql}) OR {magnitude} >= 1e{whole} THEN {overflow} \
         {exact}ELSE list_transform([{units}], lambda float_units: \
         CASE WHEN float_units >= CAST({limit} AS HUGEINT) THEN {overflow} \
         WHEN float_units >= CAST({FLOAT_DECIMAL_UNITS_LIMIT} AS HUGEINT) THEN {unproven} \
         ELSE CAST(CAST(CASE WHEN {sql} < 0 THEN -float_units ELSE float_units END AS DECIMAL(38,0)) \
         * CAST('1e-{scale}' AS DECIMAL(38,{scale})) AS {target}) END)[1] END)",
        whole = precision - scale
    );
    Ok(bound(value, sql, &body))
}

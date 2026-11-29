//! The floating-point functions of a DOUBLE, exact or within their last-place divergence.

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::numbers::double;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// The rewrite of the floating-point function `name`, `None` when no rewrite handles it.
pub(crate) fn math_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "DEGREES" => |values| unary(values, "degrees"),
        "RADIANS" => |values| unary(values, "radians"),
        "SIN" => |values| unary(values, "sin"),
        "COS" => |values| unary(values, "cos"),
        "ASIN" => |values| unary(values, "asin"),
        "ATAN" => |values| unary(values, "atan"),
        "RINT" => rint,
        "LN" | "LOG" => ln,
        "POW" | "POWER" => pow,
        _ => return None,
    };
    Some(rewrite)
}

/// `function(x)` of one number read as DOUBLE.
fn unary(values: &[Emitted], function: &str) -> Option<Emitted> {
    let [value] = values else { return None };
    Some(typed(
        format!("{function}({})", double(value)?),
        DatabricksType::Double,
    ))
}

/// `RINT(x)`: the nearest whole DOUBLE, ties to even, keeping the sign of zero, as Math.rint.
fn rint(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    Some(typed(
        format!("round_even({}, 0)", double(value)?),
        DatabricksType::Double,
    ))
}

/// `LN(x)` and one-argument `LOG(x)`: NULL for x at or below zero, as Spark's logarithms give.
fn ln(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    let x = double(value)?;
    Some(typed(
        format!("(CASE WHEN {x} <= 0 THEN NULL ELSE ln({x}) END)"),
        DatabricksType::Double,
    ))
}

/// `POW(x, y)`: NaN for a NaN exponent and for ±1 to an infinite one, as Java's pow gives.
fn pow(values: &[Emitted]) -> Option<Emitted> {
    let [base, exponent] = values else {
        return None;
    };
    let (x, y) = (double(base)?, double(exponent)?);
    Some(typed(
        format!(
            "(CASE WHEN {x} IS NULL THEN NULL \
             WHEN isnan({y}) OR (abs({x}) = 1 AND isinf({y})) THEN CAST('NaN' AS DOUBLE) \
             ELSE pow({x}, {y}) END)"
        ),
        DatabricksType::Double,
    ))
}

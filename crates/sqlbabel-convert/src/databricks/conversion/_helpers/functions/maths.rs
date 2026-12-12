//! The floating-point functions of a DOUBLE, exact or within their last-place divergence.

use crate::databricks::conversion::_helpers::expressions::literals::{bound, typed};
use crate::databricks::conversion::_helpers::functions::numbers::double;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::models::{DatabricksType, Emitted};
use crate::databricks::maths::constants::{
    EXPM1_WHOLE, HYPOT_DIRECT, MATH_BOUND, SINH_EXPM1, SINH_HALVED, SINH_SMALL,
};

/// The rewrite of the floating-point function `name`, `None` when no rewrite handles it.
pub(crate) fn math_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "DEGREES" => |values| unary(values, "degrees"),
        "RADIANS" => |values| unary(values, "radians"),
        "SIN" => |values| unary(values, "sin"),
        "COS" => |values| unary(values, "cos"),
        "ASIN" => |values| unary(values, "asin"),
        "ATAN" => |values| unary(values, "atan"),
        "ACOS" => |values| unary(values, "acos"),
        "ACOSH" => |values| unary(values, "acosh"),
        "ASINH" => |values| unary(values, "asinh"),
        "ATANH" => |values| unary(values, "atanh"),
        "CBRT" => |values| unary(values, "cbrt"),
        "COSH" => |values| unary(values, "cosh"),
        "TANH" => |values| unary(values, "tanh"),
        "TAN" => |values| unary(values, "tan"),
        "EXP" => |values| unary(values, "exp"),
        "COT" => |values| reciprocal(values, "tan"),
        "SEC" => |values| reciprocal(values, "cos"),
        "CSC" => |values| reciprocal(values, "sin"),
        "RINT" => rint,
        "LN" | "LOG" => |values| logarithm(values, "0", |x| format!("ln({x})")),
        "LOG10" => |values| logarithm(values, "0", |x| format!("log10({x})")),
        "LOG2" => |values| logarithm(values, "0", |x| format!("(ln({x}) / ln(2.0))")),
        "LOG1P" => |values| formula(values, log1p),
        "EXPM1" => |values| formula(values, expm1),
        "SINH" => |values| formula(values, sinh),
        "POW" | "POWER" => pow,
        "ATAN2" => atan2,
        "HYPOT" => hypot,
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

/// `1 / function(x)`, as Spark's COT, SEC and CSC compute: ±Infinity where the function is ±0.
fn reciprocal(values: &[Emitted], function: &str) -> Option<Emitted> {
    let [value] = values else { return None };
    Some(typed(
        format!("(1.0 / {function}({}))", double(value)?),
        DatabricksType::Double,
    ))
}

/// `body` of one number read as DOUBLE and bound once, for a formula that reads it several times.
fn formula(values: &[Emitted], body: fn(&str) -> String) -> Option<Emitted> {
    let [value] = values else { return None };
    Some(typed(
        bound(&double(value)?, MATH_BOUND, &body(MATH_BOUND)),
        DatabricksType::Double,
    ))
}

/// A logarithm: NULL for x at or below `asymptote`, as Spark's logarithms give, else `body` of x.
fn logarithm(values: &[Emitted], asymptote: &str, body: fn(&str) -> String) -> Option<Emitted> {
    let [value] = values else { return None };
    let x = double(value)?;
    Some(typed(
        format!(
            "(CASE WHEN {x} <= {asymptote} THEN NULL ELSE {} END)",
            body(&x)
        ),
        DatabricksType::Double,
    ))
}

/// exp(x) - 1 without its cancellation near zero, by Kahan's correction: within 2 ulps where exp is within 1.
fn expm1(x: &str) -> String {
    let e = format!("exp({x})");
    format!(
        "(CASE WHEN {x} > {EXPM1_WHOLE} THEN {e} WHEN {e} = 1 THEN {x} WHEN {e} - 1 = -1 THEN -1.0 \
         ELSE ({e} - 1) * {x} / ln({e}) END)"
    )
}

/// ln(1 + x) without its cancellation near zero, by Kahan's correction, within 2 ulps where ln is within 1: NULL for x at or below -1, as Spark gives. The quotient x / (u - 1), near 1, is taken first, so a large x does not overflow.
fn log1p(x: &str) -> String {
    let u = format!("(1 + {x})");
    format!(
        "(CASE WHEN {x} <= -1 THEN NULL WHEN isinf({x}) OR {u} = 1 THEN {x} \
         ELSE ln({u}) * ({x} / ({u} - 1)) END)"
    )
}

/// SINH as fdlibm computes it from expm1 rather than the platform's sinh, which GNU libc 2.44 gets wrong by far more than the last digits.
fn sinh(x: &str) -> String {
    let a = format!("abs({x})");
    let t = expm1(&a);
    let h = format!("(CASE WHEN {x} < 0 THEN -0.5 ELSE 0.5 END)");
    format!(
        "(CASE WHEN {x} = 0 OR isnan({x}) OR isinf({x}) THEN {x} \
         WHEN {a} < {SINH_SMALL} THEN {h} * (2 * {t} - {t} * {t} / ({t} + 1)) \
         WHEN {a} < {SINH_EXPM1} THEN {h} * ({t} + {t} / ({t} + 1)) \
         WHEN {a} < {SINH_HALVED} THEN {h} * exp({a}) \
         ELSE {h} * exp(0.5 * {a}) * exp(0.5 * {a}) END)"
    )
}

/// `RINT(x)`: the nearest whole DOUBLE, ties to even, keeping the sign of zero, as Math.rint.
fn rint(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    Some(typed(
        format!("round_even({}, 0)", double(value)?),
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

/// `ATAN2(y, x)`: each argument plus 0.0 first, as Spark adds it, so -0.0 reads as 0.0.
fn atan2(values: &[Emitted]) -> Option<Emitted> {
    let [y, x] = values else { return None };
    Some(typed(
        format!("atan2({} + 0.0, {} + 0.0)", double(y)?, double(x)?),
        DatabricksType::Double,
    ))
}

/// `HYPOT(x, y)`: Infinity where either is infinite, as Java's hypot gives even beside NaN; the squares summed directly where they neither overflow nor underflow, else scaled by the larger magnitude.
fn hypot(values: &[Emitted]) -> Option<Emitted> {
    let [x, y] = values else { return None };
    let (x, y) = (double(x)?, double(y)?);
    let p = MATH_BOUND;
    let (a, b) = (format!("{p}['x']"), format!("{p}['y']"));
    let m = format!("greatest(abs({a}), abs({b}))");
    let (low, high) = HYPOT_DIRECT;
    let body = format!(
        "(CASE WHEN isinf({a}) OR isinf({b}) THEN CAST('Infinity' AS DOUBLE) \
         WHEN {m} = 0 OR {m} BETWEEN {low} AND {high} THEN sqrt({a} * {a} + {b} * {b}) \
         ELSE {m} * sqrt(pow({a} / {m}, 2) + pow({b} / {m}, 2)) END)"
    );
    Some(typed(
        bound(&format!("{{'x': {x}, 'y': {y}}}"), p, &body),
        DatabricksType::Double,
    ))
}

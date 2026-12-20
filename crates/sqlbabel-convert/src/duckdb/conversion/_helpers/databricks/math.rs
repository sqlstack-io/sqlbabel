//! Fold exact operations and check rounding bounds over closed numeric inputs.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    binary_literal, bound_column, expression, typed_text,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::functions::DUCKDB_FACTORIAL_LIMIT;
use crate::duckdb::conversion::_helpers::support::tree::refused_function;
use crate::duckdb::conversion::constants::{ATANH_SMALL_INPUT, MATH_RULE};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

const ZERO: f64 = 0.0;
const UNIT: f64 = 1.0;

/// Reject mixed signs of zero because SQL equality cannot distinguish them.
pub(super) fn numeric_values(node: &Value, index: usize) -> Option<Vec<Option<f64>>> {
    let mut rows = vec![node];
    let mut values: Vec<Option<f64>> = Vec::new();
    let mut zero = None;
    while let Some(row) = rows.pop() {
        if let Some(union) = row.get("union") {
            rows.extend([&union["right"], &union["left"]]);
            continue;
        }
        let cell = &row["select"]["expressions"][index]["alias"]["this"];
        let value = cell.get("cast").map_or(cell, |cast| &cast["this"]);
        if value.get("null").is_some() {
            values.push(None);
            continue;
        }
        let literal = value
            .get("neg")
            .map_or(value, |neg| &neg["this"])
            .get("literal")?;
        let text = literal["value"].as_str()?;
        let Ok(mut x) = text.parse::<f64>() else {
            return None;
        };
        if value.get("neg").is_some() && (x != ZERO || text.contains(['e', 'E'])) {
            x = -x;
        }
        if x == ZERO
            && zero
                .replace(x.to_bits())
                .is_some_and(|bits| bits != x.to_bits())
        {
            return None;
        }
        values.push(Some(x));
    }
    Some(values)
}

/// Look through an already checked DOUBLE cast, keeping decimal inputs separate.
pub(super) fn double_input<'a>(
    node: &Value,
    input: &'a DatabricksInput,
) -> Option<&'a (String, Vec<Option<f64>>)> {
    let cast = node.get("cast")?;
    if !matches!(target_type(&cast["to"]), Ok(DuckdbType::Double)) {
        return None;
    }
    let Ok((key, ty)) = bound_column(&cast["this"]["column"], input) else {
        return None;
    };
    let values = match ty {
        DuckdbType::Double => &input.numeric_values,
        DuckdbType::Decimal { .. } => &input.cast_values,
        _ => return None,
    };
    values.iter().find(|(name, _)| *name == key)
}

/// Guard the native call before a comparison, filter or other consumer can use a rounded value.
pub(super) fn exact_result(
    op: &str,
    args: &[Value],
    input: &DatabricksInput,
    body: String,
) -> Result<String, Refusal> {
    let invalid = || refused_function(op, "expected literal numeric columns".to_owned());
    let lookup = |arg: &Value| {
        if let Some(values) = double_input(arg, input) {
            return Ok(values);
        }
        let (key, ty) = bound_column(arg.get("column").ok_or_else(invalid)?, input)?;
        if ty == DuckdbType::Double
            && let Some(values) = input.cast_values.iter().find(|(k, _)| *k == key)
        {
            return Ok(values);
        }
        input
            .numeric_values
            .iter()
            .find(|(k, _)| *k == key)
            .ok_or_else(invalid)
    };
    let (key, values) = lookup(&args[0])?;
    let other = args.get(1).map(lookup).transpose()?;
    let fold = other.is_none()
        && (args[0].get("cast").is_some() || input.cast_values.iter().any(|(k, _)| k == key))
        && values.iter().flatten().all(|x| {
            x.is_finite()
                && match op {
                    "acos" | "asin" | "atanh" => x.abs() <= UNIT,
                    "acosh" => *x >= UNIT,
                    "ln" | "log" | "log10" => *x > ZERO,
                    _ => true,
                }
        });
    let literal = |v: f64| typed_text(&format!("{v:?}"), DuckdbType::Double).ok_or_else(invalid);
    let mut checks: Vec<String> = Vec::new();
    for (i, &value) in values.iter().enumerate() {
        let Some(x) = value else { continue };
        let mut condition = format!("CAST(`{key}` AS DOUBLE) = {}", literal(x)?);
        if fold && x == ZERO {
            let sign = if x.is_sign_negative() {
                "LIKE"
            } else {
                "NOT LIKE"
            };
            condition.push_str(&format!(
                " AND CAST(CAST(`{key}` AS DOUBLE) AS STRING) {sign} '-%'"
            ));
        }
        let expected = match op {
            "acos" => x.acos(),
            "acosh" => x.acosh(),
            "asin" => x.asin(),
            "asinh" => x.asinh(),
            "atan" => x.atan(),
            "atanh" => {
                let a = x.abs();
                let ratio = if a < ATANH_SMALL_INPUT {
                    2.0 * a + 2.0 * a * a / (1.0 - a)
                } else {
                    2.0 * a / (1.0 - a)
                };
                (0.5 * ratio.ln_1p()).copysign(x)
            }
            "atan2" => {
                let (second, ys) = other.ok_or_else(invalid)?;
                let Some(y) = ys[i] else { continue };
                condition.push_str(&format!(
                    " AND CAST(`{second}` AS DOUBLE) = {}",
                    literal(y)?
                ));
                x.atan2(y)
            }
            "cos" => x.cos(),
            "cosh" => x.cosh(),
            "cot" => x.tan().recip(),
            "exp" => x.exp(),
            "ln" => x.ln(),
            "log" | "log10" => x.log10(),
            "sin" => x.sin(),
            "sinh" => x.sinh(),
            "tan" => x.tan(),
            "tanh" => x.tanh(),
            _ => return Err(invalid()),
        };
        checks.push(format!("WHEN {condition} THEN {}", literal(expected)?));
    }
    if checks.is_empty() || (other.is_none() && values.iter().flatten().all(|v| !v.is_finite())) {
        return Ok(body);
    }
    let null = other.map_or_else(String::new, |(second, _)| format!(" OR `{second}` IS NULL"));
    let expected = checks.join(" ");
    if fold {
        return Ok(format!(
            "CASE WHEN `{key}` IS NULL THEN CAST(NULL AS DOUBLE) {expected} ELSE RAISE_ERROR('Unexpected DOUBLE input') END"
        ));
    }
    Ok(format!(
        "IF(`{key}` IS NULL{null} OR ({body}) = CASE {expected} END, {body}, RAISE_ERROR('Math result differs from DuckDB'))"
    ))
}

/// Bound each native result against the source platform's libm, never a relative epsilon.
pub(super) fn rounded_result(
    call: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
    index: usize,
) -> Result<String, Refusal> {
    let (op, args) = scalar(call)?;
    let invalid = || refused_function(&op, "expected a literal numeric column".to_owned());
    let [arg] = args else { return Err(invalid()) };
    if matches!(op.as_str(), "sin") && double_input(arg, input).is_some() {
        let _rule = log.rule(MATH_RULE);
        let (x, _) = expression(arg, input, log)?;
        return exact_result(&op, args, input, format!("SIN({x})"));
    }
    let (key, _) = bound_column(arg.get("column").ok_or_else(invalid)?, input)?;
    let (_, values) = input
        .numeric_values
        .iter()
        .find(|(k, _)| *k == key)
        .ok_or_else(invalid)?;
    let _rule = log.rule(MATH_RULE);
    let x = format!("CAST(`{key}` AS DOUBLE)");
    let (body, evaluate): (_, fn(f64) -> f64) = match op.as_str() {
        "sin" => (format!("SIN({x})"), f64::sin),
        "cbrt" => (format!("CBRT({x})"), f64::cbrt),
        "log2" => (
            format!(
                "CASE WHEN {x} < 0 THEN CAST('NaN' AS DOUBLE) WHEN {x} = 0 THEN CAST('-Infinity' AS DOUBLE) ELSE LOG2({x}) END"
            ),
            f64::log2,
        ),
        _ => return Err(invalid()),
    };
    let literal = |v: f64| typed_text(&format!("{v:?}"), DuckdbType::Double).ok_or_else(invalid);
    let mut checks: Vec<String> = Vec::new();
    for &value in values.iter().flatten() {
        let y = evaluate(value);
        if y.is_finite() {
            let lo = literal(y.next_down())?;
            let hi = literal(y.next_up())?;
            checks.push(format!(
                "({x} = {} AND ({body}) BETWEEN {lo} AND {hi})",
                literal(value)?
            ));
        } else {
            checks.push(format!("{x} = {}", literal(value)?));
        }
    }
    let mark = log.divergence_mark();
    log.divergence("math_last_place", &op);
    log.column_divergences(mark..mark + 1, index);
    if values.iter().flatten().all(|v| !v.is_finite()) {
        return Ok(body);
    }
    let check = checks.join(" OR ");
    Ok(format!(
        "IF({x} IS NULL OR {check}, {body}, RAISE_ERROR('Math result exceeds one ULP'))"
    ))
}

fn next_after(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        f64::NAN
    } else if x < y {
        x.next_up()
    } else if x > y {
        x.next_down()
    } else {
        y
    }
}

/// Require exact products and keep their rounding residuals above underflow.
fn power(mut base: f64, exponent: f64) -> Option<f64> {
    const MIN_PRODUCT: f64 = f64::MIN_POSITIVE / f64::EPSILON * 4.0;
    if exponent.fract() != ZERO || exponent.abs() > f64::from(f64::MANTISSA_DIGITS) {
        return None;
    }
    if exponent < ZERO {
        let reciprocal = base.recip();
        if !reciprocal.is_normal() || base.mul_add(reciprocal, -1.0) != ZERO {
            return None;
        }
        base = reciprocal;
    }
    let mut product = 1.0;
    let mut remaining = exponent.abs();
    while remaining > ZERO {
        let next = product * base;
        if base.is_finite()
            && base != ZERO
            && (!next.is_finite()
                || next.abs() < MIN_PRODUCT
                || base.mul_add(product, -next) != ZERO)
        {
            return None;
        }
        product = next;
        remaining -= 1.0;
    }
    Some(product)
}

/// Fold exact INTEGER inputs, leaving overflow checks in the selected branch.
pub(super) fn integer_call(
    name: &str,
    args: &[Value],
    input: &DatabricksInput,
) -> Option<(String, DuckdbType)> {
    let character = |n| {
        let bytes = binary_literal(char::from_u32(n)?.to_string().as_bytes());
        Some(format!("DECODE({bytes}, 'UTF-8')"))
    };
    if matches!(name, "chr")
        && let Some(n) = integer(&args[0])
        && let Ok(code) = u32::try_from(n)
    {
        return Some((character(code)?, DuckdbType::Varchar));
    }
    let lookup = |arg: &Value| {
        let Ok((key, _)) = bound_column(arg.get("column")?, input) else {
            return None;
        };
        input.numeric_values.iter().find(|(k, _)| *k == key)
    };
    let (key, values) = lookup(&args[0])?;
    let other = match args.get(1) {
        Some(arg) => Some(lookup(arg)?),
        None => None,
    };
    let (ty, spelling) = if matches!(name, "chr") {
        (DuckdbType::Varchar, "STRING")
    } else {
        (DuckdbType::Hugeint, "DECIMAL(38,0)")
    };
    let integer =
        |v: f64| (v >= ZERO && v.fract() == ZERO && v <= f64::from(i32::MAX)).then_some(v as u32);
    let mut arms = String::new();
    for (i, value) in values.iter().enumerate() {
        let Some(x) = value else { continue };
        let mut condition = format!("`{key}` = {x}");
        let y = if let Some((k, ys)) = other {
            let Some(y) = ys[i] else { continue };
            condition.push_str(&format!(" AND `{k}` = {y}"));
            Some(integer(y)?)
        } else {
            None
        };
        if !matches!(name, "chr") && *x == f64::from(i32::MIN) {
            arms.push_str(&format!(
                " WHEN {condition} THEN CAST(ABS(`{key}`) AS {spelling})"
            ));
            continue;
        }
        let n = integer(*x)?;
        let text = if matches!(name, "chr") {
            character(n)?
        } else if y.is_none() && i128::from(n) > DUCKDB_FACTORIAL_LIMIT {
            let last = (1..=DUCKDB_FACTORIAL_LIMIT).product::<i128>();
            format!("CAST('{last}' AS {spelling}) * `{key}`")
        } else {
            let result = if let Some(k) = y {
                if k > n {
                    0
                } else {
                    (1..=k.min(n - k)).try_fold(1_u128, |a, j| {
                        Some(a.checked_mul(u128::from(n - j + 1))? / u128::from(j))
                    })?
                }
            } else {
                (1..=n).try_fold(1_u128, |a, j| a.checked_mul(u128::from(j)))?
            };
            if result >= 10_u128.pow(38) {
                return None;
            }
            format!("CAST('{result}' AS {spelling})")
        };
        arms.push_str(&format!(" WHEN {condition} THEN {text}"));
    }
    let null = format!("CAST(NULL AS {spelling})");
    Some((
        if arms.is_empty() {
            null
        } else {
            format!("CASE{arms} ELSE {null} END")
        },
        ty,
    ))
}

pub(super) fn math_call(
    name: &str,
    (left, right): (&Value, Option<&Value>),
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Boolean, Double};
    let _rule = log.rule(MATH_RULE);
    let invalid = || {
        refused_function(
            name,
            "expected exact numeric results over literal columns".to_owned(),
        )
    };
    let lookup = |arg: &Value| {
        let (key, ty) = bound_column(arg.get("column").ok_or_else(invalid)?, input)?;
        if ty != Double && !matches!(name, "pow" | "power") {
            return Err(invalid());
        }
        input
            .numeric_values
            .iter()
            .find(|(k, _)| *k == key)
            .ok_or_else(invalid)
    };
    let (key, values) = lookup(left)?;
    let other = right.map(lookup).transpose()?;
    let double = |x: f64| typed_text(&format!("{x:?}"), Double).ok_or_else(invalid);
    let (ty, spelling) = if !matches!(name, "signbit") {
        (Double, "DOUBLE")
    } else {
        (Boolean, "BOOLEAN")
    };
    let mut sql = String::new();
    for (i, &value) in values.iter().enumerate() {
        let Some(x) = value else { continue };
        let mut condition = format!("CAST(`{key}` AS DOUBLE) = {}", double(x)?);
        let result = if let Some((key, values)) = other {
            let Some(y) = values[i] else { continue };
            condition.push_str(&format!(" AND CAST(`{key}` AS DOUBLE) = {}", double(y)?));
            double(if matches!(name, "nextafter") {
                next_after(x, y)
            } else {
                power(x, y).ok_or_else(invalid)?
            })?
        } else if matches!(name, "signbit") {
            x.is_sign_negative().to_string()
        } else {
            double(gamma_limit(name, x).ok_or_else(invalid)?)?
        };
        sql.push_str(&format!(" WHEN {condition} THEN {result}"));
    }
    let null = format!("CAST(NULL AS {spelling})");
    Ok((
        if sql.is_empty() {
            null
        } else {
            format!("CASE{sql} ELSE {null} END")
        },
        ty,
    ))
}

/// Only exact identities, poles and limits avoid a platform-specific approximation.
fn gamma_limit(name: &str, x: f64) -> Option<f64> {
    let log = matches!(name, "lgamma");
    if x.is_nan() || x == f64::INFINITY {
        Some(x)
    } else if x == ZERO {
        Some(if log { f64::INFINITY } else { x.recip() })
    } else if x == f64::NEG_INFINITY || (x < ZERO && x.fract() == ZERO) {
        Some(if log { f64::INFINITY } else { f64::NAN })
    } else if matches!(x, 1.0 | 2.0) {
        Some(if log { ZERO } else { 1.0 })
    } else {
        None
    }
}

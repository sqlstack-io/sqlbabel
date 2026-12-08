//! Literals: numbers typed as DuckDB types them, strings, blobs and NULL.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::support::tree::{field, outside, refused, understood};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// The most digits a DuckDB DECIMAL holds; a decimal literal with more is a DOUBLE.
const MAX_DECIMAL_PRECISION: usize = 38;

/// A literal node.
pub(crate) fn literal(payload: &Value) -> Result<Emitted, Refusal> {
    let literal = understood(payload, "literal", &["literal_type", "value"])?;
    let value = field(literal, "value").as_str().unwrap_or_default();
    match field(literal, "literal_type").as_str().unwrap_or_default() {
        "number" => number(value, false),
        "string" | "escape_string" | "dollar_string" => Ok(constant(
            Constant::Text(value.to_owned()),
            DuckdbType::Varchar,
        )),
        "hex_string" => hex_blob(value),
        "bit_string" => Err(outside(
            "literal",
            "a bit string is a BIT, which BigQuery has no type for".to_owned(),
        )),
        kind => Err(refused(
            "literal",
            format!("no rule converts a {kind} literal"),
        )),
    }
}

/// A bare `NULL`.
pub(crate) fn null() -> Emitted {
    constant(Constant::Null, DuckdbType::Null)
}

/// A number as written, negated when `negative`, typed as DuckDB types the literal.
pub(crate) fn number(text: &str, negative: bool) -> Result<Emitted, Refusal> {
    let digits: String = text.chars().filter(|character| *character != '_').collect();
    if digits.bytes().all(|byte| byte.is_ascii_digit()) && !digits.is_empty() {
        return integer(text, &digits, negative);
    }
    if digits.contains(['e', 'E']) {
        let value = digits.parse::<f64>().map_err(|_| unread(text))?;
        if !value.is_finite() {
            return Err(unread(text));
        }
        let value = if negative { -value } else { value };
        return Ok(constant(Constant::Double(value), DuckdbType::Double));
    }
    let Some((whole, fraction)) = digits.split_once('.') else {
        return Err(unread(text));
    };
    if !(whole.bytes().chain(fraction.bytes())).all(|byte| byte.is_ascii_digit()) {
        return Err(unread(text));
    }
    let precision = whole.len() + fraction.len();
    if precision > MAX_DECIMAL_PRECISION {
        return Err(outside(
            "literal",
            format!(
                "`{text}` has more digits than a DECIMAL holds, so DuckDB reads it as a DOUBLE no rule writes"
            ),
        ));
    }
    let unscaled: i128 = format!("{whole}{fraction}").parse().unwrap_or_default();
    let data_type = DuckdbType::Decimal {
        precision: u8::try_from(precision.max(1)).unwrap_or(38),
        scale: u8::try_from(fraction.len()).unwrap_or(38),
    };
    let unscaled = if negative { -unscaled } else { unscaled };
    decimal(unscaled, data_type)
}

/// An integer literal: INTEGER when it fits 32 bits, BIGINT when 64, HUGEINT when 128.
fn integer(text: &str, digits: &str, negative: bool) -> Result<Emitted, Refusal> {
    let magnitude: i128 = digits.parse().map_err(|_| unread(text))?;
    let value = if negative { -magnitude } else { magnitude };
    let data_type = [DuckdbType::INTEGER, DuckdbType::BIGINT]
        .into_iter()
        .find(|candidate| fits(value, *candidate))
        .unwrap_or(DuckdbType::Hugeint);
    let mut emitted = integer_value(value, data_type)?;
    emitted.integer_literal = true;
    Ok(emitted)
}

/// A known integer of `data_type`, refused beyond INT64, which BigQuery cannot hold.
pub(crate) fn integer_value(value: i128, data_type: DuckdbType) -> Result<Emitted, Refusal> {
    if i64::try_from(value).is_err() {
        return Err(outside(
            "literal",
            format!("{value} is outside INT64, the one integer type BigQuery has"),
        ));
    }
    let mut emitted = constant(Constant::Int(value), data_type);
    if value == i128::from(i64::MIN) {
        emitted.sql = format!("CAST('{value}' AS INT64)");
    }
    emitted.atomic = value >= 0;
    Ok(emitted)
}

/// A known DECIMAL, refused unless BigQuery's NUMERIC holds every value of its type.
pub(crate) fn decimal(unscaled: i128, data_type: DuckdbType) -> Result<Emitted, Refusal> {
    numeric_fits(data_type)?;
    Ok(constant(Constant::Decimal(unscaled), data_type))
}

/// Whether BigQuery's NUMERIC, 29 digits before the point and 9 after, holds every value of `data_type`.
pub(crate) fn numeric_fits(data_type: DuckdbType) -> Result<(), Refusal> {
    match data_type {
        DuckdbType::Decimal { precision, scale } if scale <= 9 && precision - scale <= 29 => Ok(()),
        DuckdbType::Decimal { .. } => Err(outside(
            "decimal",
            format!(
                "{} holds values BigQuery's NUMERIC, 29 digits before the point and 9 after, does not",
                data_type.name()
            ),
        )),
        _ => Ok(()),
    }
}

/// Whether `value` is a value of the integer type `data_type`.
pub(crate) fn fits(value: i128, data_type: DuckdbType) -> bool {
    data_type
        .integer_range()
        .is_some_and(|(low, high)| low <= value && value <= high)
}

fn hex_blob(text: &str) -> Result<Emitted, Refusal> {
    let bytes: Option<Vec<u8>> = (text.len() % 2 == 0)
        .then(|| {
            (0..text.len())
                .step_by(2)
                .map(|index| u8::from_str_radix(text.get(index..index + 2)?, 16).ok())
                .collect()
        })
        .flatten();
    match bytes {
        Some(bytes) => Ok(constant(Constant::Bytes(bytes), DuckdbType::Blob)),
        None => Err(refused(
            "literal",
            format!("no rule reads the hex string `{text}`"),
        )),
    }
}

fn unread(text: &str) -> Refusal {
    refused("literal", format!("no rule reads the number `{text}`"))
}

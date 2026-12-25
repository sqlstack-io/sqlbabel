//! Literals: numbers typed as DuckDB types them, strings, blobs and NULL.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::expressions::temporal::temporal_text;
use crate::duckdb::conversion::_helpers::support::scope::{Limits, Site};
use crate::duckdb::conversion::_helpers::support::tree::{field, outside, refused, understood};
use crate::duckdb::conversion::constants::{
    MAX_DECIMAL_PRECISION, NUMERIC_INTEGER_DIGITS, NUMERIC_SCALE,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// A literal node.
pub(crate) fn literal(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let literal = understood(payload, "literal", &["literal_type", "value"])?;
    let value = field(literal, "value").as_str().unwrap_or_default();
    match field(literal, "literal_type").as_str().unwrap_or_default() {
        "number" => number(value, false, site.limits),
        "string" | "escape_string" | "dollar_string" => Ok(constant(
            Constant::Text(value.to_owned()),
            DuckdbType::Varchar,
        )),
        "tagged_dollar_string" => match field(literal, "value").get(0).and_then(Value::as_str) {
            Some(body) => Ok(constant(
                Constant::Text(body.to_owned()),
                DuckdbType::Varchar,
            )),
            None => Err(refused(
                "literal",
                "the tagged dollar string has no body".to_owned(),
            )),
        },
        "hex_string" => hex_blob(value),
        "date" => temporal_text(value, DuckdbType::Date, false, site),
        "timestamp" => temporal_text(value, DuckdbType::Timestamp, false, site),
        "time" => temporal_text(value, DuckdbType::Time, false, site),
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
pub(crate) fn number(text: &str, negative: bool, limits: Limits) -> Result<Emitted, Refusal> {
    let digits: String = text.chars().filter(|character| *character != '_').collect();
    if digits.bytes().all(|byte| byte.is_ascii_digit()) && !digits.is_empty() {
        return integer(text, &digits, negative, limits);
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
    if precision > usize::from(MAX_DECIMAL_PRECISION) {
        return Err(refused(
            "literal",
            format!(
                "`{text}` has more digits than a DECIMAL holds, so DuckDB reads it as a DOUBLE no rule writes"
            ),
        ));
    }
    let unscaled: i128 = format!("{whole}{fraction}")
        .parse()
        .map_err(|_| unread(text))?;
    let data_type = DuckdbType::Decimal {
        precision: u8::try_from(precision.max(1)).unwrap_or(MAX_DECIMAL_PRECISION),
        scale: u8::try_from(fraction.len()).unwrap_or(MAX_DECIMAL_PRECISION),
    };
    let unscaled = if negative { -unscaled } else { unscaled };
    decimal(unscaled, data_type, limits)
}

/// An integer literal: INTEGER when it fits 32 bits, BIGINT when 64, HUGEINT when 128. DuckDB types -2147483648 as BIGINT, as the magnitude of INTEGER's minimum does not fit an INTEGER.
fn integer(text: &str, digits: &str, negative: bool, limits: Limits) -> Result<Emitted, Refusal> {
    let magnitude: i128 = digits.parse().map_err(|_| unread(text))?;
    let value = if negative { -magnitude } else { magnitude };
    let data_type = [DuckdbType::INTEGER, DuckdbType::BIGINT]
        .into_iter()
        .filter(|candidate| value != i128::from(i32::MIN) || *candidate != DuckdbType::INTEGER)
        .find(|candidate| fits(value, *candidate))
        .unwrap_or(DuckdbType::Hugeint);
    let mut emitted = integer_value(value, data_type, limits)?;
    emitted.integer_literal = true;
    Ok(emitted)
}

/// A known integer of `data_type`, refused beyond what the target holds: INT64 on BigQuery.
pub(crate) fn integer_value(
    value: i128,
    data_type: DuckdbType,
    limits: Limits,
) -> Result<Emitted, Refusal> {
    if limits == Limits::BigQuery && i64::try_from(value).is_err() {
        return Err(refused(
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

/// A known DECIMAL, refused unless the target holds every value of its type.
pub(crate) fn decimal(
    unscaled: i128,
    data_type: DuckdbType,
    limits: Limits,
) -> Result<Emitted, Refusal> {
    numeric_fits(data_type, limits)?;
    Ok(constant(Constant::Decimal(unscaled), data_type))
}

/// Whether the target holds every value of `data_type`: on BigQuery, whether NUMERIC, 29 digits before the point and 9 after, does.
pub(crate) fn numeric_fits(data_type: DuckdbType, limits: Limits) -> Result<(), Refusal> {
    if limits == Limits::ClickHouse {
        return Ok(());
    }
    match data_type {
        DuckdbType::Decimal { precision, scale }
            if scale <= NUMERIC_SCALE && precision - scale <= NUMERIC_INTEGER_DIGITS =>
        {
            Ok(())
        }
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
    let bytes: Option<Vec<u8>> = text
        .len()
        .is_multiple_of(2)
        .then(|| text.as_bytes().chunks(2).map(hex_byte).collect())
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

/// Two hexadecimal digits as the byte they spell.
fn hex_byte(pair: &[u8]) -> Option<u8> {
    pair.iter().all(u8::is_ascii_hexdigit).then(|| {
        pair.iter()
            .fold(0, |byte, digit| byte * 16 + hex_digit(*digit))
    })
}

fn hex_digit(digit: u8) -> u8 {
    match digit {
        b'0'..=b'9' => digit - b'0',
        _ => digit.to_ascii_lowercase() - b'a' + 10,
    }
}

//! Literals: numbers, strings, bytes, booleans and NULL, each typed as BigQuery types it.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::temporal::temporal_literal;
use crate::bigquery::conversion::_helpers::support::guards::quoted_text;
use crate::bigquery::conversion::_helpers::support::tree::{field, refused, understood};
use crate::bigquery::conversion::constants::{DOUBLE_ZERO, NUMERIC_SCALE};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// The most significant digits a double's shortest text may have for DuckDB's DECIMAL literal to read as that double.
const EXACT_DECIMAL_DIGITS: usize = 15;
/// The most digits after the point a DECIMAL literal may have for DuckDB to divide by an exact power of ten.
const EXACT_DECIMAL_SCALE: usize = 22;

/// A literal node: a number, a string or a byte string of any spelling.
pub(crate) fn literal(payload: &Value, log: &ProvenanceLog) -> Result<Emitted, Refusal> {
    let literal = understood(payload, "literal", &["literal_type", "value"])?;
    let value = field(literal, "value");
    match (field(literal, "literal_type").as_str(), value.as_str()) {
        (Some("number"), Some(text)) => number(text),
        (Some("string" | "raw_string"), Some(text)) => Ok(text_value(text)),
        (Some("byte_string" | "raw_byte_string"), Some(text)) => byte_string(text),
        (Some(kind @ ("date" | "datetime" | "time" | "timestamp")), Some(text)) => {
            temporal_literal(kind, text, (log, "node:literal"))
        }
        (Some("joined_string"), _) => joined(value, false),
        (Some("joined_bytes"), _) => joined(value, true),
        (kind, _) => Err(refused(
            "literal",
            format!(
                "no rule reads a literal of kind `{}`",
                kind.unwrap_or_default()
            ),
        )),
    }
}

/// `'a' 'b'` and `b'a' b'b'`, adjacent literals of one kind BigQuery reads as one.
fn joined(value: &Value, bytes_kind: bool) -> Result<Emitted, Refusal> {
    let parts = value
        .get(1)
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let kinds: &[&str] = match bytes_kind {
        true => &["byte_string", "raw_byte_string"],
        false => &["string", "raw_string"],
    };
    let texts: Option<Vec<&str>> = parts
        .iter()
        .map(|part| {
            let kind = part.get("literal_type").and_then(Value::as_str)?;
            kinds
                .contains(&kind)
                .then(|| part.get("value").and_then(Value::as_str))
                .flatten()
        })
        .collect();
    match (texts, bytes_kind) {
        (Some(texts), false) if !texts.is_empty() => Ok(text_value(&texts.concat())),
        (Some(texts), true) if !texts.is_empty() => byte_string(&texts.concat()),
        _ => Err(refused(
            "literal",
            "no rule joins adjacent literals of different kinds".to_owned(),
        )),
    }
}

/// A number: hexadecimal or decimal digits are INT64, a point or an exponent makes it FLOAT64.
pub(crate) fn number(text: &str) -> Result<Emitted, Refusal> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text),
    };
    if let Some(hex) = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
    {
        let hexadecimal = hex.bytes().all(|byte| byte.is_ascii_hexdigit());
        return match (hexadecimal, u64::from_str_radix(hex, 16)) {
            (true, Ok(magnitude)) => signed_int(text, negative, magnitude),
            _ => Err(out_of_range(text)),
        };
    }
    if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return match digits.parse::<u64>() {
            Ok(magnitude) => signed_int(text, negative, magnitude),
            Err(_) => Err(out_of_range(text)),
        };
    }
    let plain = digits
        .bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-'));
    match text.parse::<f64>() {
        Ok(value) if plain && value.is_finite() => Ok(float(value)),
        _ => Err(refused(
            "literal",
            format!("no rule reads the number `{text}`"),
        )),
    }
}

/// The INT64 literal of a sign and a magnitude, refused beyond its range.
fn signed_int(text: &str, negative: bool, magnitude: u64) -> Result<Emitted, Refusal> {
    let value = match negative {
        true => 0i64.checked_sub_unsigned(magnitude),
        false => 0i64.checked_add_unsigned(magnitude),
    };
    match value {
        Some(value) => Ok(int(value)),
        None => Err(out_of_range(text)),
    }
}

fn out_of_range(text: &str) -> Refusal {
    refused(
        "literal",
        format!("the integer `{text}` is outside INT64, which BigQuery rejects"),
    )
}

/// A known INT64, its digits as written but for the smallest, which DuckDB reads as a negated HUGEINT.
pub(crate) fn int(value: i64) -> Emitted {
    Emitted {
        sql: match value {
            i64::MIN => format!("CAST({value} AS BIGINT)"),
            value => value.to_string(),
        },
        data_type: BigqueryType::Int64,
        constant: Some(Constant::Int(value)),
    }
}

/// A known FLOAT64, written so DuckDB reads the same double.
pub(crate) fn float(value: f64) -> Emitted {
    let sql = match value {
        value if value.is_nan() => "CAST('NaN' AS DOUBLE)".to_owned(),
        value if value == f64::INFINITY => "CAST('Infinity' AS DOUBLE)".to_owned(),
        value if value == f64::NEG_INFINITY => "CAST('-Infinity' AS DOUBLE)".to_owned(),
        value if value == DOUBLE_ZERO && value.is_sign_negative() => {
            "CAST('-0.0' AS DOUBLE)".to_owned()
        }
        value => format!("CAST({} AS DOUBLE)", double_text(value)),
    };
    Emitted {
        sql,
        data_type: BigqueryType::Float64,
        constant: Some(Constant::Float(value)),
    }
}

/// A finite double's text: its shortest decimal when DuckDB's DECIMAL literal reads it exactly, otherwise its shortest scientific form, which DuckDB reads as a double.
fn double_text(value: f64) -> String {
    let plain = format!("{value:?}");
    let digits = plain
        .bytes()
        .filter(u8::is_ascii_digit)
        .skip_while(|digit| *digit == b'0')
        .count();
    let scale = plain
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    match !plain.contains('e') && digits <= EXACT_DECIMAL_DIGITS && scale <= EXACT_DECIMAL_SCALE {
        true => plain,
        false => format!("{value:e}"),
    }
}

/// A known NUMERIC, from exact decimal text with at most 9 digits after the point.
pub(crate) fn numeric(text: String) -> Emitted {
    Emitted {
        sql: format!("CAST({text} AS DECIMAL(38, {NUMERIC_SCALE}))"),
        data_type: BigqueryType::Numeric,
        constant: Some(Constant::Numeric(text)),
    }
}

/// A known STRING.
pub(crate) fn text_value(value: &str) -> Emitted {
    Emitted {
        sql: quoted_text(value),
        data_type: BigqueryType::String,
        constant: Some(Constant::Text(value.to_owned())),
    }
}

/// Known BYTES, as a DuckDB BLOB literal with every byte outside letters and digits escaped.
pub(crate) fn bytes(value: Vec<u8>) -> Emitted {
    let text: String = value
        .iter()
        .map(|byte| match byte.is_ascii_alphanumeric() || *byte == b' ' {
            true => char::from(*byte).to_string(),
            false => format!("\\x{byte:02X}"),
        })
        .collect();
    Emitted {
        sql: format!("CAST('{text}' AS BLOB)"),
        data_type: BigqueryType::Bytes,
        constant: Some(Constant::Bytes(value)),
    }
}

/// A byte string's bytes: the parser gives each byte as the character of that code, a UTF-8 character written in it as one character per byte.
fn byte_string(text: &str) -> Result<Emitted, Refusal> {
    let read: Result<Vec<u8>, _> = text
        .chars()
        .map(|character| u8::try_from(u32::from(character)))
        .collect();
    match read {
        Ok(read) => Ok(bytes(read)),
        Err(_) => Err(refused(
            "literal",
            "the bytes literal holds a character that is no byte".to_owned(),
        )),
    }
}

/// `TRUE` or `FALSE`.
pub(crate) fn boolean(value: bool) -> Emitted {
    Emitted {
        sql: match value {
            true => "TRUE".to_owned(),
            false => "FALSE".to_owned(),
        },
        data_type: BigqueryType::Bool,
        constant: Some(Constant::Bool(value)),
    }
}

/// A bare `NULL`.
pub(crate) fn null() -> Emitted {
    Emitted {
        sql: "NULL".to_owned(),
        data_type: BigqueryType::Null,
        constant: Some(Constant::Null),
    }
}

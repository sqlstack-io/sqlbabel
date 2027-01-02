//! Literals in their ClickHouse types, result columns as the recording reads them, conditions, and raises.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{field, outside, refused, understood};
use crate::clickhouse::conversion::constants::{
    DOUBLE_EXACT_DIGITS, LITERAL_RULE, NEGATIVE_ZERO_BITS, WHOLE_FLOAT_LIMIT,
};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// A number or string literal: an integer in the smallest unsigned type holding it, a decimal or exponent number as `Float64`, a string as `String`.
pub(crate) fn literal(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let literal = understood(payload, "literal", &["literal_type", "value"])?;
    let Some(value) = field(literal, "value").as_str() else {
        return Err(refused("literal", "the literal has no value".to_owned()));
    };
    let _rule = site.log.rule(LITERAL_RULE);
    match field(literal, "literal_type").as_str() {
        Some("string") => Ok(text_constant(value)),
        Some("number") => number(value),
        _ => Err(refused(
            "literal",
            "no rule converts this kind of literal".to_owned(),
        )),
    }
}

/// The number a literal writes.
fn number(text: &str) -> Result<Emitted, Refusal> {
    let unread = || {
        refused(
            "literal",
            format!("no rule reads the number `{text}` as ClickHouse does"),
        )
    };
    let radix = |prefix: &str, radix: u32| {
        text.strip_prefix(prefix)
            .or_else(|| text.strip_prefix(&prefix.to_ascii_uppercase()))
            .map(|digits| (digits, radix))
    };
    match text.to_ascii_lowercase().as_str() {
        "inf" | "infinity" => return Ok(float_constant(f64::INFINITY)),
        "nan" => return Ok(float_constant(f64::NAN)),
        _ => {}
    }
    if let Some((digits, radix)) = radix("0x", 16).or_else(|| radix("0b", 2)) {
        return match u64::from_str_radix(digits, radix) {
            Ok(value) => Ok(integer_constant(i128::from(value))),
            Err(_) => Err(unread()),
        };
    }
    if text.bytes().all(|byte| byte.is_ascii_digit()) {
        return text
            .parse::<u64>()
            .map(|value| integer_constant(i128::from(value)))
            .map_err(|_| unread());
    }
    let significant = text
        .split(['e', 'E'])
        .next()
        .unwrap_or(text)
        .trim_start_matches(['0', '.'])
        .bytes()
        .filter(u8::is_ascii_digit)
        .count();
    let plain = text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-'));
    match (
        plain,
        significant <= DOUBLE_EXACT_DIGITS,
        text.parse::<f64>(),
    ) {
        (true, true, Ok(value)) if value.is_finite() => Ok(float_constant(value)),
        _ => Err(unread()),
    }
}

/// An integer constant in the type ClickHouse gives it: the smallest unsigned type holding it, or for a negative one the smallest signed type.
pub(crate) fn integer_constant(value: i128) -> Emitted {
    let bits = [8u8, 16, 32, 64]
        .into_iter()
        .find(|bits| match value < 0 {
            true => value >= -(1i128 << (bits - 1)),
            false => value < (1i128 << bits),
        })
        .unwrap_or(64);
    typed_integer(value, ClickHouseType::integer(value < 0, bits))
}

/// The integer constant `value` of `data_type`, which holds it.
pub(crate) fn typed_integer(value: i128, data_type: ClickHouseType) -> Emitted {
    Emitted {
        literal: Some(Literal::Integer(value)),
        bounds: Some((value, value)),
        ..Emitted::typed(
            format!("CAST({value} AS {})", data_type.duckdb_name()),
            data_type,
            false,
        )
    }
}

/// A `Float64` constant.
pub(crate) fn float_constant(value: f64) -> Emitted {
    Emitted {
        literal: Some(Literal::Float(value.to_bits())),
        bounds: value
            .is_finite()
            .then(|| value.trunc())
            .filter(|truncated| truncated.abs() < WHOLE_FLOAT_LIMIT)
            .map(|truncated| (truncated as i128, truncated as i128)),
        ..Emitted::typed(double_sql(value), ClickHouseType::Float64, false)
    }
}

/// A `String` constant.
pub(crate) fn text_constant(value: &str) -> Emitted {
    Emitted {
        literal: Some(Literal::Text(value.to_owned())),
        ..Emitted::typed(quoted_text(value), ClickHouseType::String, false)
    }
}

/// A DuckDB DOUBLE of `value` exactly: its shortest digits where DuckDB reads them with one correctly rounded division, else its text cast.
pub(crate) fn double_sql(value: f64) -> String {
    if value.is_nan() {
        return "CAST('nan' AS DOUBLE)".to_owned();
    }
    if value.is_infinite() {
        return match value.is_sign_positive() {
            true => "CAST('inf' AS DOUBLE)".to_owned(),
            false => "CAST('-inf' AS DOUBLE)".to_owned(),
        };
    }
    let digits = format!("{value:?}");
    let significant = digits
        .trim_start_matches('-')
        .trim_start_matches(['0', '.'])
        .bytes()
        .take_while(|byte| *byte != b'e')
        .filter(u8::is_ascii_digit)
        .count();
    match (digits.contains('e'), significant <= DOUBLE_EXACT_DIGITS) {
        (false, true) if value.to_bits() != NEGATIVE_ZERO_BITS => {
            format!("CAST({digits} AS DOUBLE)")
        }
        _ => format!("CAST('{digits}' AS DOUBLE)"),
    }
}

/// `NULL`, of ClickHouse's type `Nullable(Nothing)`.
pub(crate) fn null(site: Site<'_>) -> Emitted {
    let _rule = site.log.rule(LITERAL_RULE);
    Emitted::typed("NULL".to_owned(), ClickHouseType::Nothing, true)
}

/// `true` or `false`, of type `Bool`.
pub(crate) fn boolean(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let boolean = understood(payload, "boolean", &["value"])?;
    let _rule = site.log.rule(LITERAL_RULE);
    let value = field(boolean, "value").as_bool() == Some(true);
    Ok(Emitted {
        literal: Some(Literal::Integer(i128::from(value))),
        bounds: Some((i128::from(value), i128::from(value))),
        ..Emitted::typed(value.to_string(), ClickHouseType::Bool, false)
    })
}

/// A string as a DuckDB literal.
pub(crate) fn quoted_text(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// DuckDB SQL raising `message` as a value of `data_type`.
pub(crate) fn raise(message: &str, data_type: &ClickHouseType) -> String {
    format!(
        "CAST(error({}) AS {})",
        quoted_text(message),
        data_type.duckdb_name()
    )
}

/// A result column as the recording reads it: a bare NULL as text, as the recording holds `Nothing`.
pub(crate) fn rendered(emitted: &Emitted) -> String {
    match emitted.data_type {
        ClickHouseType::Nothing => "CAST(NULL AS VARCHAR)".to_owned(),
        ClickHouseType::Uuid => format!("CAST({} AS VARCHAR)", emitted.sql),
        _ => emitted.sql.clone(),
    }
}

/// `value` as a DuckDB BOOLEAN condition, as ClickHouse reads a number: true when not zero, NULL when NULL.
pub(crate) fn condition(value: &Emitted, kind: &str) -> Result<String, Refusal> {
    if let Some(condition) = &value.condition {
        return Ok(condition.clone());
    }
    match (&value.data_type, &value.literal) {
        (ClickHouseType::Bool, _) => Ok(value.sql.clone()),
        (ClickHouseType::Nothing, _) => Ok("CAST(NULL AS BOOLEAN)".to_owned()),
        (_, Some(Literal::Integer(number))) => Ok((*number != 0).to_string()),
        (data_type, _) if data_type.range().is_some() || data_type.is_float() => {
            Ok(format!("({} <> 0)", value.sql))
        }
        (data_type, _) => Err(outside(
            kind,
            format!(
                "ClickHouse reads no {} value as a condition",
                data_type.written()
            ),
        )),
    }
}

/// A predicate's DuckDB BOOLEAN `condition` as the `UInt8` of 0 or 1 ClickHouse gives, NULL when it is.
pub(crate) fn predicate(condition: String, nullable: bool) -> Emitted {
    let constant = match condition.as_str() {
        "true" => Some(1),
        "false" => Some(0),
        _ => None,
    };
    let data_type = ClickHouseType::integer(false, 8);
    match constant {
        Some(value) => Emitted {
            condition: Some(condition),
            ..typed_integer(value, data_type)
        },
        None => Emitted {
            sql: format!("CAST({condition} AS UTINYINT)"),
            condition: Some(condition),
            bounds: Some((0, 1)),
            ..Emitted::typed(String::new(), data_type, nullable)
        },
    }
}

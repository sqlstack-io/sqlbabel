//! Literals: reading them as SQLite does, writing them as DuckDB SQL, and what known values prove.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::support::numbers::{number_text, real_sql};
use crate::sqlite::conversion::_helpers::support::tree::{field, refused, understood};
use crate::sqlite::conversion::constants::{
    DOUBLE_ZERO, READ_REAL_DIGITS, ROUND_UP_DIGIT, ROUNDED_DIGITS_CARRY, SQLITE_REAL_DIGITS,
    TRIMMABLE_ZEROS,
};
use crate::sqlite::conversion::models::{Emitted, Literal, StorageClass};

/// The value of a literal node, `None` for NULL; `negated` reads `-literal` as SQLite's parser does, so `-9223372036854775808` stays an integer.
pub(crate) fn literal_value(payload: &Value, negated: bool) -> Result<Option<Literal>, Refusal> {
    let literal = understood(payload, "literal", &["literal_type", "value"])?;
    let text = field(literal, "value").as_str().unwrap_or_default();
    let value = match field(literal, "literal_type").as_str() {
        Some("number") => number_literal(text, negated)?,
        Some("hex_number") => hex_literal(text, negated)?,
        Some("string") if !negated => Literal::Text(text.to_owned()),
        Some("hex_string") if !negated => Literal::Blob(blob_bytes(text)?),
        _ => {
            return Err(refused(
                "literal",
                "no rule reads this literal as SQLite does".to_owned(),
            ));
        }
    };
    Ok(Some(value))
}

/// A decimal literal: an integer when it has no point or exponent and fits 64 bits, else a real.
fn number_literal(text: &str, negated: bool) -> Result<Literal, Refusal> {
    let read = number_text(text);
    if !read.whole {
        return Err(refused(
            "literal",
            format!("no rule reads the number `{text}`"),
        ));
    }
    let signed = match negated {
        true => format!("-{text}"),
        false => text.to_owned(),
    };
    match (read.fraction, signed.parse::<i64>()) {
        (false, Ok(integer)) => Ok(Literal::Integer(integer)),
        _ => {
            let value = number_text(&signed).value;
            match plain_real_text(text) {
                true => Ok(Literal::Real(value)),
                false => Err(refused(
                    "literal",
                    format!("no rule shows `{text}` reads as the same double in both engines"),
                )),
            }
        }
    }
}

/// A hexadecimal literal: SQLite reads its at most 16 digits as a 64-bit two's complement integer.
fn hex_literal(digits: &str, negated: bool) -> Result<Literal, Refusal> {
    match (digits.len(), u64::from_str_radix(digits, 16)) {
        (1..=16, Ok(bits)) => {
            let value = bits.cast_signed();
            match negated {
                true => value
                    .checked_neg()
                    .map(Literal::Integer)
                    .ok_or_else(|| refused("literal", format!("-0x{digits} leaves 64 bits"))),
                false => Ok(Literal::Integer(value)),
            }
        }
        _ => Err(refused(
            "literal",
            format!("no rule reads the hexadecimal literal 0x{digits}"),
        )),
    }
}

/// The bytes of a blob literal's hexadecimal digits.
fn blob_bytes(digits: &str) -> Result<Vec<u8>, Refusal> {
    let invalid = || refused("literal", format!("x'{digits}' is no blob literal"));
    if !digits.len().is_multiple_of(2) {
        return Err(invalid());
    }
    (0..digits.len())
        .step_by(2)
        .map(|at| {
            digits
                .get(at..at + 2)
                .ok_or_else(invalid)
                .and_then(|pair| u8::from_str_radix(pair, 16).map_err(|_| invalid()))
        })
        .collect()
}

/// Whether the decimal `text` has at most 19 significant digits and reads as zero or a finite normal double, which both engines read as the nearest double.
fn plain_real_text(text: &str) -> bool {
    let mantissa = text.split(['e', 'E']).next().unwrap_or(text);
    let significant = mantissa
        .trim_start_matches(['+', '-', '0', '.'])
        .bytes()
        .filter(u8::is_ascii_digit)
        .count();
    let value = number_text(text).value;
    significant <= READ_REAL_DIGITS
        && (value == DOUBLE_ZERO || (value.is_finite() && value.is_normal()))
}

/// A value as DuckDB SQL of its class's DuckDB type, or of a narrower integer type when `narrow` is allowed.
pub(crate) fn literal_sql(value: &Literal) -> String {
    match value {
        Literal::Integer(integer) => integer.to_string(),
        Literal::Real(real) => real_sql(*real),
        Literal::Text(text) => text_sql(text),
        Literal::Blob(bytes) => blob_sql(bytes),
    }
}

/// Text as a DuckDB string literal.
pub(crate) fn text_sql(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// Bytes as a DuckDB blob.
fn blob_sql(bytes: &[u8]) -> String {
    let digits: String = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    format!("from_hex('{digits}')")
}

/// A literal, or NULL, as an expression.
pub(crate) fn literal_emitted(value: Option<Literal>) -> Emitted {
    let emitted = match value {
        None => Emitted::of("NULL".to_owned(), StorageClass::Null).with_values(vec![None]),
        Some(value) => Emitted {
            narrow: matches!(value, Literal::Integer(integer) if i32::try_from(integer).is_ok()),
            ..Emitted::of(literal_sql(&value), value.class())
        }
        .with_values(vec![Some(value)]),
    };
    Emitted {
        constant: true,
        ..emitted
    }
}

/// The one value of a constant expression, `None` when it is no constant or is NULL.
pub(crate) fn single(emitted: &Emitted) -> Option<&Literal> {
    match (emitted.constant, emitted.values.as_deref()) {
        (true, Some([Some(value)])) => Some(value),
        _ => None,
    }
}

/// A double's text in the fixed or exponent form both engines share: `digits` significant digits, the first at the power of ten `exponent`, written fixed when `fixed` and in exponent form otherwise, with SQLite's `.0` after a lone digit when `point`.
fn written(negative: bool, digits: &str, exponent: i32, (fixed, point): (bool, bool)) -> String {
    let sign = if negative { "-" } else { "" };
    let digits = match digits.trim_end_matches('0') {
        "" => "0",
        trimmed => trimmed,
    };
    if !fixed {
        let rest = match (&digits[1..], point) {
            ("", true) => ".0".to_owned(),
            ("", false) => String::new(),
            (rest, _) => format!(".{rest}"),
        };
        let mark = if exponent >= 0 { '+' } else { '-' };
        return format!(
            "{sign}{}{rest}e{mark}{:02}",
            &digits[..1],
            exponent.unsigned_abs()
        );
    }
    match usize::try_from(exponent) {
        Ok(whole) => {
            let integer = format!("{digits:0<width$}", width = whole + 1);
            let (integer, fraction) = integer.split_at(whole + 1);
            let fraction = match fraction {
                "" => "0",
                fraction => fraction,
            };
            format!("{sign}{integer}.{fraction}")
        }
        Err(_) => {
            let zeros = "0".repeat(exponent.unsigned_abs() as usize - 1);
            format!("{sign}0.{zeros}{digits}")
        }
    }
}

/// The text DuckDB's `CAST(x AS VARCHAR)` writes for a finite double: its shortest digits, in exponent form below 1e-4 or from 1e16.
fn duckdb_real_text(value: f64) -> String {
    let shortest = format!("{:e}", value.abs());
    let (mantissa, exponent) = shortest.split_once('e').unwrap_or((&shortest, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits = mantissa.replace('.', "");
    written(
        value.is_sign_negative(),
        &digits,
        exponent,
        (value == DOUBLE_ZERO || (-4..16).contains(&exponent), false),
    )
}

/// SQLite's `%!.17g` of a positive double from an 18-digit integer `z18` read at the power of ten `exponent`: rounded half up to 17 digits, trimmed back to fewer when the 14th to 16th digits are all 0 or all 9 and the shorter text reads back as the double, as `sqlite3FpDecode` does.
fn sqlite_digits(value: f64, z18: u64, exponent: i32) -> (String, i32) {
    let mut exponent = exponent;
    let mut rounded = z18 / 10 + u64::from(z18 % 10 >= ROUND_UP_DIGIT);
    if rounded >= ROUNDED_DIGITS_CARRY {
        rounded /= 10;
        exponent += 1;
    }
    let z = rounded.to_string();
    let bytes = z.as_bytes();
    let reads_back = |digits: &str, at: i32| {
        let written = format!("{digits}e{}", at - digits.len() as i32 + 1);
        written.parse::<f64>().is_ok_and(|read| read == value)
    };
    if bytes[15] == b'9' && bytes[14] == b'9' {
        let nines = bytes[..14]
            .iter()
            .rev()
            .take_while(|byte| **byte == b'9')
            .count();
        let kept = 14 - nines;
        let (shorter, at) = match kept {
            0 => ("1".to_owned(), exponent + 1),
            _ => {
                let raised = (z[..kept].parse::<u64>().unwrap_or(0) + 1).to_string();
                let at = exponent + raised.len() as i32 - kept as i32;
                (raised, at)
            }
        };
        if reads_back(&shorter, at) {
            return (shorter, at);
        }
    } else if exponent + 1 >= SQLITE_REAL_DIGITS || &z[13..16] == TRIMMABLE_ZEROS {
        let kept = 13
            - bytes[..13]
                .iter()
                .rev()
                .take_while(|byte| **byte == b'0')
                .count();
        if reads_back(&z[..kept], exponent) {
            return (z[..kept].to_owned(), exponent);
        }
    }
    (z, exponent)
}

/// The text SQLite writes for a double when it is certainly the text DuckDB writes, `-0.0` once `+ 0.0` makes it `0.0` as SQLite writes it: SQLite's 18-digit reading may stray by a unit in its last digit and reads one digit short just below a power of ten, so a double whose text any such stray changes, or whose leading digit is 9, is not admitted.
pub(crate) fn real_text(value: f64) -> Option<String> {
    let value = value + 0.0;
    if !value.is_finite() {
        return None;
    }
    if value == DOUBLE_ZERO {
        return Some("0.0".to_owned());
    }
    let exact = format!("{:.40e}", value.abs());
    let (mantissa, exponent) = exact.split_once('e')?;
    let Ok(exponent) = exponent.parse::<i32>() else {
        return None;
    };
    let digits = mantissa.replace('.', "");
    if digits.starts_with('9') {
        return None;
    }
    let Ok(z18) = digits.get(..18)?.parse::<u64>() else {
        return None;
    };
    let mut texts = (z18.saturating_sub(2)..=z18 + 2).map(|approximation| {
        let (digits, at) = sqlite_digits(value.abs(), approximation, exponent);
        written(
            value < DOUBLE_ZERO,
            &digits,
            at,
            ((-4..17).contains(&at), true),
        )
    });
    let first = texts.next()?;
    match texts.all(|text| text == first) && first == duckdb_real_text(value) {
        true => Some(first),
        false => None,
    }
}

/// Whether text holds only ASCII and no NUL, so DuckDB's case folding and length agree with SQLite's.
pub(crate) fn plain_text(text: &str) -> bool {
    text.is_ascii() && !text.contains('\0')
}

/// Whether a known value's text, as SQLite writes it, is DuckDB's `CAST(... AS VARCHAR)` of it.
pub(crate) fn writes_alike(value: &Literal) -> bool {
    match value {
        Literal::Integer(_) => true,
        Literal::Real(real) => real_text(*real).is_some(),
        Literal::Text(text) => !text.contains('\0'),
        Literal::Blob(bytes) => std::str::from_utf8(bytes).is_ok_and(|text| !text.contains('\0')),
    }
}

/// Whether a known text value's leading number reads alike in both engines: at most 19 significant digits, zero or a finite normal double.
pub(crate) fn reads_alike(text: &str) -> bool {
    let trimmed = text.trim_start_matches([' ', '\t', '\n', '\u{b}', '\u{c}', '\r', '+', '-']);
    let digits: String = trimmed
        .chars()
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    let significant = digits
        .trim_start_matches(['0', '.'])
        .bytes()
        .filter(u8::is_ascii_digit)
        .count();
    let value = number_text(text).value;
    significant <= READ_REAL_DIGITS
        && (value == DOUBLE_ZERO || (value.is_finite() && value.is_normal()))
}

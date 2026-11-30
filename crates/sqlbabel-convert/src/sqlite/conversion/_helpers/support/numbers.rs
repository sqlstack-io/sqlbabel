//! How SQLite reads text as a number, in Rust for the values conversion knows and as DuckDB SQL for the rest.

use crate::sqlite::conversion::constants::{
    DOUBLE_EXACT_DIGITS, DOUBLE_ZERO, INTEGER_DIGITS, NUMBER_PATTERN, SPACE_CLASS,
};
use crate::sqlite::conversion::models::Literal;

/// What SQLite's `sqlite3AtoF` reads from text: the value, whether the whole text is the number, and whether it has a fraction or exponent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NumberText {
    /// The value of the leading number, 0 when there is none.
    pub(crate) value: f64,
    /// Whether the text holds a number with nothing but space around it.
    pub(crate) whole: bool,
    /// Whether the number has a decimal point or an exponent.
    pub(crate) fraction: bool,
}

/// Whether SQLite's `sqlite3Isspace` skips `byte`.
fn space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// The leading number of `text` as `sqlite3AtoF` reads it.
pub(crate) fn number_text(text: &str) -> NumberText {
    let bytes = text.as_bytes();
    let mut at = 0;
    while bytes.get(at).copied().is_some_and(space) {
        at += 1;
    }
    let start = at;
    if matches!(bytes.get(at), Some(b'+' | b'-')) {
        at += 1;
    }
    let digits = |from: usize| {
        let mut end = from;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
        end
    };
    let whole_end = digits(at);
    let mut end = whole_end;
    let mut fraction = false;
    let mut digit = whole_end > at;
    if bytes.get(end) == Some(&b'.') {
        let fraction_end = digits(end + 1);
        if fraction_end > end + 1 || digit {
            digit |= fraction_end > end + 1;
            fraction = true;
            end = fraction_end;
        }
    }
    if !digit {
        return NumberText {
            value: 0.0,
            whole: false,
            fraction: false,
        };
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let mut exponent = end + 1;
        if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
            exponent += 1;
        }
        let exponent_end = digits(exponent);
        if exponent_end > exponent {
            fraction = true;
            end = exponent_end;
        }
    }
    let written = &text[start..end];
    let value = written
        .trim_end_matches('.')
        .parse::<f64>()
        .unwrap_or_else(|_| written.parse::<f64>().unwrap_or(0.0));
    let mut rest = end;
    while bytes.get(rest).copied().is_some_and(space) {
        rest += 1;
    }
    NumberText {
        value,
        whole: rest == bytes.len(),
        fraction,
    }
}

/// The integer of `text`'s leading digits as `sqlite3Atoi64` reads it, `None` past 64 bits.
fn leading_integer(text: &str) -> Option<i64> {
    let trimmed =
        text.trim_start_matches(|character: char| character.is_ascii() && space(character as u8));
    let (negative, digits) = match trimmed.as_bytes().first() {
        Some(b'-') => (true, &trimmed[1..]),
        Some(b'+') => (false, &trimmed[1..]),
        _ => (false, trimmed),
    };
    let end = digits
        .bytes()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(digits.len());
    let magnitude: i128 = match digits[..end].trim_start_matches('0') {
        "" => 0,
        significant if significant.len() > INTEGER_DIGITS => return None,
        significant => match significant.parse() {
            Ok(magnitude) => magnitude,
            Err(_) => return None,
        },
    };
    let value = if negative { -magnitude } else { magnitude };
    let Ok(integer) = i64::try_from(value) else {
        return None;
    };
    Some(integer)
}

/// The number arithmetic reads from text, as SQLite's `computeNumericType` reads it: an integer unless it has a fraction or leaves 64 bits.
pub(crate) fn arithmetic_number(text: &str) -> Literal {
    let read = number_text(text);
    match (read.fraction, leading_integer(text)) {
        (false, Some(integer)) => Literal::Integer(integer),
        _ => Literal::Real(read.value),
    }
}

/// The number a function reading its argument's numeric type takes from text, as `sqlite3_value_numeric_type` reads it; `None` when the text stays text.
pub(crate) fn affinity_number(text: &str) -> Option<Literal> {
    let read = number_text(text);
    if !read.whole {
        return None;
    }
    match (read.fraction, leading_integer(text)) {
        (false, Some(integer)) => Some(Literal::Integer(integer)),
        _ => Some(Literal::Real(read.value)),
    }
}

/// DuckDB SQL reading the leading number of the text `sql` as SQLite does, `0` when there is none and NULL for NULL: an integer, or a double when `real`; `nullable` when `sql` may be NULL.
pub(crate) fn leading_number_sql(sql: &str, real: bool, nullable: bool) -> String {
    let read = match real {
        true => format!(
            "coalesce(TRY_CAST(regexp_extract({sql}, '^{SPACE_CLASS}*({NUMBER_PATTERN})', 1) AS DOUBLE), 0.0)"
        ),
        false => format!(
            "coalesce(TRY_CAST(regexp_extract({sql}, '^{SPACE_CLASS}*([+-]?[0-9]+)', 1) AS BIGINT), 0)"
        ),
    };
    match nullable {
        true => format!("(CASE WHEN {sql} IS NOT NULL THEN {read} END)"),
        false => read,
    }
}

/// DuckDB SQL reading the text `sql` as a number when it is one with only space around it, else NULL: an integer, or a double when `real`.
pub(crate) fn whole_number_sql(sql: &str, real: bool) -> String {
    let (pattern, target) = match real {
        true => (NUMBER_PATTERN, "DOUBLE"),
        false => ("[+-]?[0-9]+", "BIGINT"),
    };
    format!(
        "TRY_CAST(regexp_extract({sql}, '^{SPACE_CLASS}*({pattern}){SPACE_CLASS}*$', 1) AS {target})"
    )
}

/// A double as DuckDB SQL that reads back as exactly this double.
pub(crate) fn real_sql(value: f64) -> String {
    if value.is_infinite() {
        return match value.is_sign_negative() {
            true => "CAST('-inf' AS DOUBLE)".to_owned(),
            false => "CAST('inf' AS DOUBLE)".to_owned(),
        };
    }
    if value == DOUBLE_ZERO && value.is_sign_negative() {
        return "CAST('-0.0' AS DOUBLE)".to_owned();
    }
    let shortest = format!("{value:?}");
    let significant = shortest
        .bytes()
        .take_while(|byte| *byte != b'e')
        .filter(u8::is_ascii_digit)
        .count();
    match (shortest.contains('e'), significant <= DOUBLE_EXACT_DIGITS) {
        (false, true) => format!("CAST({shortest} AS DOUBLE)"),
        _ => format!("{value:e}"),
    }
}

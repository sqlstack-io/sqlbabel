//! NUMERIC values as conversion folds them: exact decimals scaled by 10^9, rounded half away from zero as BigQuery rounds them.

use crate::bigquery::conversion::constants::{NUMERIC_SCALE, NUMERIC_WHOLE_DIGITS};

/// 10^9, one NUMERIC unit.
const UNIT: i128 = 1_000_000_000;

/// What reading text as a NUMERIC gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Reading {
    /// The value, scaled by 10^9.
    Value(i128),
    /// A number beyond NUMERIC's 29 whole digits.
    Overflow,
    /// Text that is no decimal number.
    Invalid,
}

/// Decimal text, with optional spaces around it, a sign, a point and an exponent, as a NUMERIC rounded half away from zero to 9 digits.
pub(crate) fn read_numeric(text: &str) -> Reading {
    let text = text.trim_matches(|character: char| character.is_ascii_whitespace());
    let (negative, unsigned) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => match exponent.parse::<i32>() {
            Ok(exponent) => (mantissa, exponent),
            Err(_) => return Reading::Invalid,
        },
        None => (unsigned, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits_only = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if (whole.is_empty() && fraction.is_empty()) || !digits_only(whole) || !digits_only(fraction) {
        return Reading::Invalid;
    }
    let digits: String = format!("{whole}{fraction}");
    let digits = digits.trim_start_matches('0');
    let point = i64::from(exponent) - fraction.len() as i64;
    let whole_digits = digits.len() as i64 + point;
    if whole_digits > NUMERIC_WHOLE_DIGITS as i64 + 1 {
        return Reading::Overflow;
    }
    let shift = point + NUMERIC_SCALE as i64;
    let scaled = match shift {
        shift if shift >= 0 => format!("{digits}{}", "0".repeat(shift as usize)),
        shift => {
            let cut = digits.len() as i64 + shift;
            match cut {
                cut if cut < 0 => String::new(),
                cut => {
                    let (kept, dropped) = digits.split_at(cut as usize);
                    let up = dropped
                        .as_bytes()
                        .first()
                        .is_some_and(|digit| *digit >= b'5');
                    let kept: i128 = kept.parse().unwrap_or(0);
                    return finish(negative, kept + i128::from(up));
                }
            }
        }
    };
    finish(negative, scaled.parse().unwrap_or(0))
}

/// The signed value, or an overflow past NUMERIC's range.
fn finish(negative: bool, magnitude: i128) -> Reading {
    match magnitude <= max_scaled() {
        true => Reading::Value(match negative {
            true => -magnitude,
            false => magnitude,
        }),
        false => Reading::Overflow,
    }
}

/// The largest NUMERIC, scaled.
fn max_scaled() -> i128 {
    10i128.pow((NUMERIC_WHOLE_DIGITS + NUMERIC_SCALE) as u32) - 1
}

/// A scaled NUMERIC as BigQuery writes it: no exponent, no trailing zeros after the point, no point for a whole number.
pub(crate) fn numeric_text(scaled: i128) -> String {
    let sign = match scaled < 0 {
        true => "-",
        false => "",
    };
    let magnitude = scaled.unsigned_abs();
    let whole = magnitude / UNIT as u128;
    let fraction = magnitude % UNIT as u128;
    match fraction {
        0 => format!("{sign}{whole}"),
        fraction => {
            let digits = format!("{fraction:09}");
            format!("{sign}{whole}.{}", digits.trim_end_matches('0'))
        }
    }
}

/// An INT64 as a scaled NUMERIC.
pub(crate) fn scaled_int(value: i64) -> i128 {
    i128::from(value) * UNIT
}

/// A scaled NUMERIC rounded half away from zero to an INT64, `None` beyond its range.
pub(crate) fn rounded_int(scaled: i128) -> Option<i64> {
    let half = UNIT / 2;
    let rounded = match scaled < 0 {
        true => (scaled - half) / UNIT,
        false => (scaled + half) / UNIT,
    };
    match i64::try_from(rounded) {
        Ok(value) => Some(value),
        Err(_) => None,
    }
}

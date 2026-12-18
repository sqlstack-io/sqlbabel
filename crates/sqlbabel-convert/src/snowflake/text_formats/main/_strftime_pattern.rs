//! `strftime_pattern`: a date or timestamp format as a strftime pattern, or why it refuses.

use sqlbabel_blocks::blocks::constants::NANOSECOND_DIGITS;

use crate::snowflake::text_formats::_helpers::adjacency::{
    bare_fraction, field_at, field_recorded, separator_at,
};
use crate::snowflake::text_formats::constants::BARE_FRACTION;

/// One separator or quoted literal with percent signs escaped, and the bytes consumed.
fn literal_text(written: &str) -> Option<(String, usize)> {
    let Some(quoted) = written.strip_prefix('"') else {
        let separator = separator_at(written)?;
        return Some((separator.to_string(), separator.len_utf8()));
    };
    let (literal, after) = quoted.split_once('"')?;
    if literal.is_empty() || after.starts_with('"') || literal.contains('\0') {
        return None;
    }
    Some((literal.replace('%', "%%"), written.len() - after.len()))
}

/// The remainder after FF, excluding fields with explicit precision such as FF9.
fn after_bare_fraction(rest: &str) -> Option<&str> {
    let after = rest.strip_prefix(BARE_FRACTION)?;
    (!after.starts_with(|next: char| next.is_ascii_digit())).then_some(after)
}

/// DuckDB 2.0 writes a suffix over the last three digits of a nonterminal `%n`.
pub(in crate::snowflake) fn strftime_pattern(
    format: &str,
    precision: Option<u8>,
) -> Result<String, String> {
    let unknown = || format!("the format '{format}', which no recording shows");
    let with_time = precision.is_some();
    if matches!(format, "MONMM") {
        return Ok("%B".to_owned());
    }
    if with_time && matches!(format, "T" | "F") {
        return Ok(format.to_owned());
    }
    let upper = format.to_ascii_uppercase();
    let mut rest = upper.as_str();
    let mut pattern = String::new();
    let mut previous: Option<&str> = None;
    while !rest.is_empty() {
        if matches!(
            (previous, precision),
            (Some("FF9"), _) | (Some(BARE_FRACTION), Some(NANOSECOND_DIGITS))
        ) {
            return Err(format!(
                "the format '{format}', where DuckDB overwrites nanoseconds with the suffix"
            ));
        }
        let written = &format[format.len() - rest.len()..];
        if let Some(after) = after_bare_fraction(rest) {
            pattern.push_str(bare_fraction(previous, precision).ok_or_else(unknown)?);
            rest = after;
            previous = Some(BARE_FRACTION);
            continue;
        }
        match field_at(rest, with_time) {
            Some((token, replacement, _)) => {
                if !field_recorded(token, previous, written) {
                    return Err(unknown());
                }
                pattern.push_str(replacement);
                rest = &rest[token.len()..];
                previous = Some(token);
            }
            None => {
                previous = None;
                let (literal, length) = literal_text(written).ok_or_else(unknown)?;
                pattern.push_str(&literal);
                rest = &rest[length..];
            }
        }
    }
    Ok(pattern)
}

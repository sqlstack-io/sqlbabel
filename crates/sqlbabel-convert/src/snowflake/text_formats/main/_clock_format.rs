//! `clock_format`: whether a TIME format names only recorded clock fields.

use crate::snowflake::text_formats::constants::CLOCK_FORMAT_FIELDS;

/// Text-to-time conversions can guard submicrosecond input before a formatter sees it.
pub(in crate::snowflake) fn clock_format(written: &str, nanoseconds: bool) -> bool {
    let mut rest = written;
    while !rest.is_empty() {
        if nanoseconds && let Some(tail) = rest.strip_prefix("FF9") {
            rest = tail;
            continue;
        }
        let Some(field) = CLOCK_FORMAT_FIELDS
            .iter()
            .find(|field| rest.starts_with(**field))
        else {
            return false;
        };
        rest = &rest[field.len()..];
    }
    true
}

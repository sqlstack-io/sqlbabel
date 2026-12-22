//! The text of quoted tokens, decoded as ClickHouse's `readQuotedStringWithSQLStyle` reads it.

use crate::scan::main::decoded_bytes::decoded_bytes;

/// The value a string or quoted-name token stands for, from its text as written.
pub fn unquote(text: &str) -> String {
    if let Some(inner) = text
        .strip_prefix('\u{2018}')
        .and_then(|rest| rest.strip_suffix('\u{2019}'))
        .or_else(|| {
            text.strip_prefix('\u{201C}')
                .and_then(|rest| rest.strip_suffix('\u{201D}'))
        })
    {
        return inner.to_owned();
    }
    match decoded_bytes(text).map(String::from_utf8) {
        Some(Ok(value)) => value,
        Some(Err(_)) | None => text.to_owned(),
    }
}

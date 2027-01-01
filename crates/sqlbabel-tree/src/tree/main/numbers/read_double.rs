//! `read_double`: a number written as floating point, rounded to 64 bits as every warehouse does.

use crate::tree::models::{DoubleConstant, Unread};

/// `text` when it is digits with at most one point, then perhaps an exponent, such as `1.5`, `1e3` or `2.5E-3`. One too large for 64 bits is not read.
pub fn read_double(text: &str) -> Result<DoubleConstant, Unread> {
    let known =
        |byte: u8| byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-');
    let starts_as_number = text.starts_with(|first: char| first.is_ascii_digit() || first == '.');
    if !starts_as_number || !text.bytes().all(known) {
        return Err(Unread::Unsupported);
    }
    let value: f64 = text.parse().map_err(|_| Unread::Unsupported)?;
    if !value.is_finite() {
        return Err(Unread::Unsupported);
    }
    Ok(DoubleConstant {
        bits: value.to_bits(),
    })
}

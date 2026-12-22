//! Byte escapes and doubled delimiters in quoted strings and identifiers.

use crate::scan::constants::{HEX_ESCAPE_DIGITS, HEX_RADIX};

/// Hex escapes supply bytes, which together may encode one UTF-8 character.
pub(crate) fn decoded_bytes(text: &str) -> Option<Vec<u8>> {
    let [quote @ (b'\'' | b'"' | b'`'), body @ .., close] = text.as_bytes() else {
        return Some(text.as_bytes().to_vec());
    };
    if quote != close {
        return None;
    }
    let mut decoded: Vec<u8> = Vec::with_capacity(body.len());
    let mut characters = body.iter().copied().peekable();
    while let Some(character) = characters.next() {
        if character == *quote && characters.peek() == Some(quote) {
            characters.next();
            decoded.push(*quote);
            continue;
        }
        if character != b'\\' {
            decoded.push(character);
            continue;
        }
        let escaped = characters.next()?;
        match escaped {
            b'b' => decoded.push(b'\x08'),
            b'f' => decoded.push(b'\x0C'),
            b'n' => decoded.push(b'\n'),
            b'r' => decoded.push(b'\r'),
            b't' => decoded.push(b'\t'),
            b'0' => decoded.push(b'\0'),
            b'a' => decoded.push(b'\x07'),
            b'v' => decoded.push(b'\x0B'),
            b'e' => decoded.push(b'\x1B'),
            b'x' => {
                let mut code = 0;
                for _ in 0..HEX_ESCAPE_DIGITS {
                    code = code * HEX_RADIX + char::from(characters.next()?).to_digit(HEX_RADIX)?;
                }
                let Ok(byte) = u8::try_from(code) else {
                    return None;
                };
                decoded.push(byte);
            }
            b'N' => {}
            b'\\' | b'\'' | b'"' | b'`' | b'/' | b'=' => decoded.push(escaped),
            other => {
                decoded.push(b'\\');
                decoded.push(other);
            }
        }
    }
    Some(decoded)
}

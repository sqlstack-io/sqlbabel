//! BigQuery's canonical text of a JSON value, computed when converting: object keys sorted bytewise with the first of duplicates kept, no spaces, integers within INT64 or UINT64 kept and other numbers written as BigQuery writes a double.

use std::collections::BTreeMap;

use crate::bigquery::conversion::constants::{
    DOUBLE_ZERO, JSON_FIRST_PRINTABLE, JSON_FIRST_PRINTABLE_BYTE,
};

/// The exponent at or past which, or below `PLAIN_DOUBLE_BELOW`, BigQuery writes a double in scientific form.
const SCIENTIFIC_FROM: i32 = 15;
/// The exponent below which BigQuery writes a double in scientific form.
const PLAIN_DOUBLE_BELOW: i32 = -4;
/// The control characters DuckDB escapes with upper-case hex digits where BigQuery writes lower-case ones.
const UPPER_HEX_CONTROLS: &[char] = &[
    '\u{0B}', '\u{0E}', '\u{0F}', '\u{1A}', '\u{1B}', '\u{1C}', '\u{1D}', '\u{1E}', '\u{1F}',
];

/// A JSON value as BigQuery holds it.
#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    /// An integer within INT64 or UINT64, as its digits.
    Integer(String),
    Double(f64),
    Text(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

/// A JSON document's canonical text and whether DuckDB, reading it, writes it otherwise; an error where BigQuery rejects the text.
pub(crate) fn canonical_json(text: &str) -> Result<(String, bool), String> {
    let mut reader = Reader {
        text: text.as_bytes(),
        at: 0,
    };
    let value = reader.value()?;
    reader.space();
    if reader.at != reader.text.len() {
        return Err(format!("unexpected text at byte {}", reader.at));
    }
    Ok(write(&value))
}

/// A double as BigQuery writes it in JSON: its shortest digits, in scientific form below 1e-4 or from 1e15, with `.0` when integral.
pub(crate) fn double_json(value: f64) -> String {
    if value == DOUBLE_ZERO {
        return match value.is_sign_negative() {
            true => "-0.0".to_owned(),
            false => "0.0".to_owned(),
        };
    }
    let scientific = format!("{value:e}");
    let (mantissa, exponent): (&str, i32) = match scientific.split_once('e') {
        Some((mantissa, exponent)) => match exponent.parse::<i32>() {
            Ok(exponent) => (mantissa, exponent),
            Err(_) => (mantissa, 0),
        },
        None => (&scientific, 0),
    };
    if !(PLAIN_DOUBLE_BELOW..SCIENTIFIC_FROM).contains(&exponent) {
        let sign = match exponent < 0 {
            true => '-',
            false => '+',
        };
        return format!("{mantissa}e{sign}{:02}", exponent.abs());
    }
    let plain = format!("{value}");
    match plain.contains('.') {
        true => plain,
        false => format!("{plain}.0"),
    }
}

/// `value`'s canonical text, and true where DuckDB writes some part otherwise: a double in scientific form or a control character it escapes in upper case.
fn write(value: &Json) -> (String, bool) {
    match value {
        Json::Null => ("null".to_owned(), false),
        Json::Bool(true) => ("true".to_owned(), false),
        Json::Bool(false) => ("false".to_owned(), false),
        Json::Integer(digits) => (digits.clone(), false),
        Json::Double(number) => {
            let text = double_json(*number);
            let rewritten = text.contains('e');
            (text, rewritten)
        }
        Json::Text(text) => (write_text(text), text.contains(UPPER_HEX_CONTROLS)),
        Json::Array(items) => {
            let mut out = String::from('[');
            let mut rewritten = false;
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                let (item_text, item_rewritten) = write(item);
                out.push_str(&item_text);
                rewritten |= item_rewritten;
            }
            out.push(']');
            (out, rewritten)
        }
        Json::Object(members) => {
            let mut out = String::from('{');
            let mut rewritten = false;
            for (index, (key, member)) in members.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&write_text(key));
                rewritten |= key.contains(UPPER_HEX_CONTROLS);
                out.push(':');
                let (member_text, member_rewritten) = write(member);
                out.push_str(&member_text);
                rewritten |= member_rewritten;
            }
            out.push('}');
            (out, rewritten)
        }
    }
}

/// A JSON string as BigQuery writes it: quotes, backslashes and control characters escaped, every other character as itself.
pub(crate) fn write_text(text: &str) -> String {
    let mut out = String::from('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            control if u32::from(control) < JSON_FIRST_PRINTABLE => {
                out.push_str(&format!("\\u{:04x}", u32::from(control)));
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// A strict JSON reader over the document's bytes.
struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    /// Skips JSON whitespace.
    fn space(&mut self) {
        while matches!(self.text.get(self.at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    /// Consumes `word` or fails.
    fn word(&mut self, word: &str) -> Result<(), String> {
        match self.text[self.at..].starts_with(word.as_bytes()) {
            true => {
                self.at += word.len();
                Ok(())
            }
            false => Err(format!("invalid literal at byte {}", self.at)),
        }
    }

    /// One value after optional whitespace.
    fn value(&mut self) -> Result<Json, String> {
        self.space();
        match self.text.get(self.at) {
            Some(b'n') => self.word("null").map(|()| Json::Null),
            Some(b't') => self.word("true").map(|()| Json::Bool(true)),
            Some(b'f') => self.word("false").map(|()| Json::Bool(false)),
            Some(b'"') => self.string().map(Json::Text),
            Some(b'[') => self.array(),
            Some(b'{') => self.object(),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(format!("no value at byte {}", self.at)),
        }
    }

    /// `[value, ...]`.
    fn array(&mut self) -> Result<Json, String> {
        self.at += 1;
        let mut items: Vec<Json> = Vec::new();
        self.space();
        if self.text.get(self.at) == Some(&b']') {
            self.at += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value()?);
            self.space();
            match self.text.get(self.at) {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err(format!("expected , or ] at byte {}", self.at)),
            }
        }
    }

    /// `{"key": value, ...}`, keeping the first of duplicate keys.
    fn object(&mut self) -> Result<Json, String> {
        self.at += 1;
        let mut members: BTreeMap<String, Json> = BTreeMap::new();
        self.space();
        if self.text.get(self.at) == Some(&b'}') {
            self.at += 1;
            return Ok(Json::Object(members));
        }
        loop {
            self.space();
            if self.text.get(self.at) != Some(&b'"') {
                return Err(format!("expected a key at byte {}", self.at));
            }
            let key = self.string()?;
            self.space();
            self.word(":")?;
            let value = self.value()?;
            members.entry(key).or_insert(value);
            self.space();
            match self.text.get(self.at) {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Json::Object(members));
                }
                _ => return Err(format!("expected , or }} at byte {}", self.at)),
            }
        }
    }

    /// A quoted string, its escapes read.
    fn string(&mut self) -> Result<String, String> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let start = self.at;
            while let Some(&byte) = self.text.get(self.at) {
                if byte == b'"' || byte == b'\\' || byte < JSON_FIRST_PRINTABLE_BYTE {
                    break;
                }
                self.at += 1;
            }
            out.push_str(
                std::str::from_utf8(&self.text[start..self.at])
                    .map_err(|_| "invalid UTF-8".to_owned())?,
            );
            match self.text.get(self.at) {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.at += 1;
                    let escaped = self.text.get(self.at).copied();
                    self.at += 1;
                    match escaped {
                        Some(b'"') => out.push('"'),
                        Some(b'\\') => out.push('\\'),
                        Some(b'/') => out.push('/'),
                        Some(b'b') => out.push('\u{08}'),
                        Some(b'f') => out.push('\u{0C}'),
                        Some(b'n') => out.push('\n'),
                        Some(b'r') => out.push('\r'),
                        Some(b't') => out.push('\t'),
                        Some(b'u') => out.push(self.code_point()?),
                        _ => return Err(format!("invalid escape at byte {}", self.at)),
                    }
                }
                _ => return Err(format!("unterminated string at byte {}", self.at)),
            }
        }
    }

    /// The character of `\uXXXX`, joining a surrogate pair.
    fn code_point(&mut self) -> Result<char, String> {
        let high = self.hex4()?;
        let point = match high {
            0xD800..=0xDBFF => {
                self.word("\\u")?;
                let low = self.hex4()?;
                if !(0xDC00..=0xDFFF).contains(&low) {
                    return Err("unpaired surrogate".to_owned());
                }
                0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)
            }
            0xDC00..=0xDFFF => return Err("unpaired surrogate".to_owned()),
            other => other,
        };
        char::from_u32(point).ok_or_else(|| "invalid code point".to_owned())
    }

    /// Four hex digits.
    fn hex4(&mut self) -> Result<u32, String> {
        let invalid = format!("invalid \\u escape at byte {}", self.at);
        let Some(digits) = self.text.get(self.at..self.at + 4) else {
            return Err(invalid);
        };
        let digits = match std::str::from_utf8(digits) {
            Ok(digits) => digits,
            Err(_) => return Err(invalid),
        };
        let digits = match u32::from_str_radix(digits, 16) {
            Ok(digits) => digits,
            Err(_) => return Err(invalid),
        };
        self.at += 4;
        Ok(digits)
    }

    /// A number: an integer within INT64 or UINT64 kept as written without a sign on zero, any other a double.
    fn number(&mut self) -> Result<Json, String> {
        let start = self.at;
        if self.text.get(self.at) == Some(&b'-') {
            self.at += 1;
        }
        let digits = self.digits();
        let leading_zero = digits > 1 && self.text[self.at - digits] == b'0';
        if digits == 0 || leading_zero {
            return Err(format!("invalid number at byte {start}"));
        }
        let mut integral = true;
        if self.text.get(self.at) == Some(&b'.') {
            self.at += 1;
            integral = false;
            if self.digits() == 0 {
                return Err(format!("invalid number at byte {start}"));
            }
        }
        if matches!(self.text.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            integral = false;
            if matches!(self.text.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if self.digits() == 0 {
                return Err(format!("invalid number at byte {start}"));
            }
        }
        let token = std::str::from_utf8(&self.text[start..self.at])
            .map_err(|_| "invalid UTF-8".to_owned())?;
        if integral {
            if let Ok(number) = token.parse::<i64>() {
                return Ok(Json::Integer(number.to_string()));
            }
            if let Ok(number) = token.parse::<u64>() {
                return Ok(Json::Integer(number.to_string()));
            }
        }
        match token.parse::<f64>() {
            Ok(number) if number.is_finite() => Ok(Json::Double(number)),
            _ => Err(format!("number overflow parsing '{token}'")),
        }
    }

    /// The count of digits consumed.
    fn digits(&mut self) -> usize {
        let start = self.at;
        while matches!(self.text.get(self.at), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        self.at - start
    }
}

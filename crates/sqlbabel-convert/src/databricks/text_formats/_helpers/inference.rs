//! Databricks's JSON schema inference: reading a value's type, merging two values' types, and naming a type.

use crate::databricks::text_formats::constants::JSON_DECIMAL_DIGITS;
use crate::databricks::text_formats::models::{Inferred, Reader};

/// The Databricks name of `inferred`, a null type named STRING; `None` for an empty struct.
pub(in crate::databricks) fn named(inferred: &Inferred) -> Option<String> {
    Some(match inferred {
        Inferred::Null | Inferred::String => "STRING".to_owned(),
        Inferred::Bigint => "BIGINT".to_owned(),
        Inferred::Double => "DOUBLE".to_owned(),
        Inferred::Decimal(digits) => format!("DECIMAL({digits},0)"),
        Inferred::Boolean => "BOOLEAN".to_owned(),
        Inferred::Array(element) => format!("ARRAY<{}>", named(element)?),
        Inferred::Struct(fields) if fields.is_empty() => return None,
        Inferred::Struct(fields) => {
            let fields: Option<Vec<String>> = fields
                .iter()
                .map(|(name, inferred)| Some(format!("{name}: {}", named(inferred)?)))
                .collect();
            format!("STRUCT<{}>", fields?.join(", "))
        }
    })
}

/// The type of two values in one array or field, as Databricks merges them: a null gives way, BIGINT widens to DOUBLE, a scalar beside a string is STRING, and arrays and structs merge by element and by field; `None` for any other pair, as no recording shows how Databricks merges it.
fn merged(left: Inferred, right: Inferred) -> Option<Inferred> {
    match (left, right) {
        (left, right) if left == right => Some(left),
        (Inferred::Null, other) | (other, Inferred::Null) => Some(other),
        (Inferred::Bigint, Inferred::Double) | (Inferred::Double, Inferred::Bigint) => {
            Some(Inferred::Double)
        }
        (
            Inferred::String,
            Inferred::Bigint | Inferred::Double | Inferred::Boolean | Inferred::String,
        )
        | (Inferred::Bigint | Inferred::Double | Inferred::Boolean, Inferred::String) => {
            Some(Inferred::String)
        }
        (Inferred::Array(left), Inferred::Array(right)) => {
            Some(Inferred::Array(Box::new(merged(*left, *right)?)))
        }
        (Inferred::Struct(left), Inferred::Struct(right)) => merged_fields(left, right),
        _ => None,
    }
}

/// The fields of two structs merged by name, sorted; `None` where two names are alike but for case.
fn merged_fields(
    left: Vec<(String, Inferred)>,
    right: Vec<(String, Inferred)>,
) -> Option<Inferred> {
    let mut fields = left;
    for (name, inferred) in right {
        match fields
            .iter()
            .position(|(known, _)| known.eq_ignore_ascii_case(&name))
        {
            Some(at) if fields[at].0 == name => {
                let known = std::mem::replace(&mut fields[at].1, Inferred::Null);
                fields[at].1 = merged(known, inferred)?;
            }
            Some(_) => return None,
            None => fields.push((name, inferred)),
        }
    }
    fields.sort_by(|(left, _), (right, _)| left.cmp(right));
    Some(Inferred::Struct(fields))
}

/// Whether Databricks writes `name` in a schema without backquotes.
fn plain(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

impl Reader<'_> {
    /// Skips the whitespace JSON allows between tokens.
    pub(in crate::databricks) fn blank(&mut self) {
        while matches!(self.bytes.get(self.at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    /// The next byte after whitespace, consumed when it is `expected`.
    fn take(&mut self, expected: u8) -> bool {
        self.blank();
        let taken = self.bytes.get(self.at) == Some(&expected);
        self.at += usize::from(taken);
        taken
    }

    /// The type of the next value.
    pub(in crate::databricks) fn value(&mut self) -> Option<Inferred> {
        self.blank();
        match *self.bytes.get(self.at)? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(|_| Inferred::String),
            b't' => self.word("true", Inferred::Boolean),
            b'f' => self.word("false", Inferred::Boolean),
            b'n' => self.word("null", Inferred::Null),
            _ => self.number(),
        }
    }

    /// `inferred` when the text continues with `word`.
    fn word(&mut self, word: &str, inferred: Inferred) -> Option<Inferred> {
        let found = self.bytes[self.at..].starts_with(word.as_bytes());
        self.at += word.len() * usize::from(found);
        found.then_some(inferred)
    }

    /// The text of a string as written, escapes and all; `None` for one unclosed or holding a raw control character.
    fn string(&mut self) -> Option<&str> {
        let start = self.at + 1;
        let mut at = start;
        loop {
            match *self.bytes.get(at)? {
                b'"' => break,
                b'\\' => at += 2,
                byte if byte < b' ' => return None,
                _ => at += 1,
            }
        }
        self.at = at + 1;
        self.text.get(start..at)
    }

    /// The type of a number: BIGINT, a DECIMAL of its digits beyond 64 bits, or DOUBLE for a fraction or an exponent.
    fn number(&mut self) -> Option<Inferred> {
        let start = self.at;
        while matches!(
            self.bytes.get(self.at),
            Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
        ) {
            self.at += 1;
        }
        let text = self.text.get(start..self.at)?;
        let digits = text.strip_prefix('-').unwrap_or(text);
        let (whole, rest) = digits.split_at(digits.find(['.', 'e', 'E']).unwrap_or(digits.len()));
        let (fraction, exponent) = rest.split_at(rest.find(['e', 'E']).unwrap_or(rest.len()));
        let exponent = exponent
            .get(1..)
            .map(|exponent| exponent.strip_prefix(['+', '-']).unwrap_or(exponent));
        let numeral =
            |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        let spelled = numeral(whole)
            && !(whole.len() > 1 && whole.starts_with('0'))
            && fraction.strip_prefix('.').is_none_or(numeral)
            && exponent.is_none_or(numeral);
        let limit = match text.starts_with('-') {
            true => i64::MIN.unsigned_abs().to_string(),
            false => i64::MAX.to_string(),
        };
        let within = (whole.len(), whole) <= (limit.len(), limit.as_str());
        match (spelled, rest.is_empty(), within) {
            (false, _, _) => None,
            (true, false, _) => Some(Inferred::Double),
            (true, true, true) => Some(Inferred::Bigint),
            (true, true, false) if whole.len() <= JSON_DECIMAL_DIGITS => {
                Some(Inferred::Decimal(whole.len()))
            }
            (true, true, false) => None,
        }
    }

    /// The type of an array: its elements merged, a null type for none.
    fn array(&mut self) -> Option<Inferred> {
        self.at += 1;
        let mut element = Inferred::Null;
        if self.take(b']') {
            return Some(Inferred::Array(Box::new(element)));
        }
        loop {
            element = merged(element, self.value()?)?;
            if self.take(b']') {
                return Some(Inferred::Array(Box::new(element)));
            }
            self.take(b',').then_some(())?;
        }
    }

    /// The type of an object: its fields sorted by name, each a plain name unlike the others but for case.
    fn object(&mut self) -> Option<Inferred> {
        self.at += 1;
        let mut fields: Vec<(String, Inferred)> = Vec::new();
        if self.take(b'}') {
            return Some(Inferred::Struct(fields));
        }
        loop {
            self.blank();
            (self.bytes.get(self.at) == Some(&b'"')).then_some(())?;
            let name = self.string()?.to_owned();
            self.take(b':').then_some(())?;
            let inferred = self.value()?;
            let nested_empty = matches!(&inferred, Inferred::Struct(inner) if inner.is_empty());
            let alike = fields
                .iter()
                .any(|(known, _)| known.eq_ignore_ascii_case(&name));
            (plain(&name) && !alike && !nested_empty).then_some(())?;
            fields.push((name, inferred));
            if self.take(b'}') {
                fields.sort_by(|(left, _), (right, _)| left.cmp(right));
                return Some(Inferred::Struct(fields));
            }
            self.take(b',').then_some(())?;
        }
    }
}

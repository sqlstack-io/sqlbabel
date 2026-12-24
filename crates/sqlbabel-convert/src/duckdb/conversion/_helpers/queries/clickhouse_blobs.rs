//! DuckDB's BLOB functions over ClickHouse's `String`, which holds any bytes as a BLOB does.
//!
//! Hashes, hex, base64 and lengths read bytes alike on both engines. DuckDB raises on malformed hex, binary or base64 text and on a BLOB that is not UTF-8 where ClickHouse returns a value, so those calls convert only while every known argument is well formed.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{Input, unsupported};
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// A DuckDB call reading or building a BLOB, or `None` when another rule owns `name`.
pub(crate) fn blob_call(
    name: &str,
    (args, nodes): (&[(String, DuckdbType)], &[Value]),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let text = DuckdbType::Varchar;
    let blob = DuckdbType::Blob;
    let bytes_like = |ty: &DuckdbType| matches!(ty, DuckdbType::Varchar | DuckdbType::Blob);
    Ok(Some(match (name, args) {
        ("md5" | "sha1" | "sha256", [(s, ty)]) if bytes_like(ty) => {
            let func = match name {
                "md5" => "MD5",
                "sha1" => "SHA1",
                _ => "SHA256",
            };
            (format!("lower(hex({func}({s})))"), text)
        }
        ("to_base64" | "base64", [(s, ty)]) if *ty == blob => (format!("base64Encode({s})"), text),
        ("octet_length", [(s, ty)]) if *ty == blob => {
            (format!("toInt64(length({s}))"), DuckdbType::BIGINT)
        }
        ("encode", [(s, ty)]) if *ty == text => (s.clone(), blob),
        ("decode", [(s, ty)]) if *ty == blob => {
            if !known(&nodes[0], input, log)?
                .iter()
                .all(|b| std::str::from_utf8(b).is_ok())
            {
                return Err(unsupported("decode of non-UTF-8 bytes"));
            }
            (s.clone(), text)
        }
        ("unhex" | "from_hex", [(s, ty)]) if *ty == text => {
            if !known(&nodes[0], input, log)?
                .iter()
                .all(|b| b.iter().all(u8::is_ascii_hexdigit))
            {
                return Err(unsupported("unhex of non-hex text"));
            }
            (format!("unhex({s})"), blob)
        }
        ("unbin" | "from_binary", [(s, ty)]) if *ty == text => {
            if !known(&nodes[0], input, log)?
                .iter()
                .all(|b| b.iter().all(|c| matches!(c, b'0' | b'1')))
            {
                return Err(unsupported("unbin of non-binary text"));
            }
            (format!("unbin({s})"), blob)
        }
        ("from_base64", [(s, ty)]) if *ty == text => {
            if !known(&nodes[0], input, log)?.iter().all(|b| base64_text(b)) {
                return Err(unsupported("from_base64 of malformed text"));
            }
            (format!("base64Decode({s})"), blob)
        }
        _ => return Ok(None),
    }))
}

/// Every non-NULL value a column or literal argument holds, as bytes.
fn known(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<Vec<Vec<u8>>, Refusal> {
    let mut out = Vec::new();
    for value in input.values(node, log)? {
        match value {
            Constant::Null => {}
            Constant::Text(s) => out.push(s.into_bytes()),
            Constant::Bytes(b) => out.push(b),
            _ => return Err(unsupported("BLOB argument")),
        }
    }
    Ok(out)
}

/// Whether `text` is canonical base64, which both engines decode alike: padded groups of four from the standard alphabet, `=` only at the end, and zero bits under the padding.
fn base64_text(text: &[u8]) -> bool {
    let (body, unused_bits) = match text {
        [body @ .., b'=', b'='] => (body, 4),
        [body @ .., b'='] => (body, 2),
        _ => (text, 0),
    };
    let digit = |c: &u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    text.len() % 4 == 0
        && body.iter().all(|c| digit(c).is_some())
        && body
            .last()
            .and_then(digit)
            .is_none_or(|last| last & ((1 << unused_bits) - 1) == 0)
}

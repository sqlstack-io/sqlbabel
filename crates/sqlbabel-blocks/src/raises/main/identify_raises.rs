//! `identify_raises`: gives each raise waiting for an ID the ID of the expression it is in.

use sqlbabel_diagnostics::failures::constants::RAISE_ID_MARKER;

use crate::raises::_helpers::slots::{content_hash, content_id, raise_slots};
use crate::steps::constants::{CLOSING, MARKER_CLOSE, MARKER_OPEN, OPERAND_TAG, SITE_TAG};

/// The hex digits of a step marker's nonce.
const NONCE_DIGITS: usize = 16;

/// `sql` with each unidentified raise given the hash of its tag and the ID-free SQL without step markers, and the IDs.
pub fn identify_raises(sql: &str) -> (String, Vec<String>) {
    let slots = raise_slots(sql);
    if !slots.iter().any(|slot| slot.unidentified) {
        return (sql.to_owned(), Vec::new());
    }
    let mut content = String::with_capacity(sql.len());
    let mut copied = 0;
    for slot in &slots {
        content.push_str(&sql[copied..slot.marker.start]);
        copied = slot.marker.end;
    }
    content.push_str(&sql[copied..]);
    let content = content_hash(&without_step_markers(&content));
    let mut tagged: Vec<(&str, String)> = Vec::new();
    let mut identified = String::with_capacity(sql.len());
    let mut ids: Vec<String> = Vec::new();
    copied = 0;
    for slot in slots.iter().filter(|slot| slot.unidentified) {
        let tag = &sql[slot.tag.clone()];
        let id = match tagged.iter().find(|(seen, _)| *seen == tag) {
            Some((_, id)) => id.clone(),
            None => {
                let id = content_id(content, tag);
                tagged.push((tag, id.clone()));
                id
            }
        };
        identified.push_str(&sql[copied..slot.marker.start]);
        identified.push(RAISE_ID_MARKER);
        identified.push_str(&id);
        copied = slot.marker.end;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    identified.push_str(&sql[copied..]);
    (identified, ids)
}

/// `sql` without its step markers, whose nonces differ per conversion while the SQL left once they are stripped does not; a delimiter outside a well-formed marker, as a literal may hold, stays.
fn without_step_markers(sql: &str) -> String {
    let mut kept = String::with_capacity(sql.len());
    let mut rest = sql;
    while let Some(open) = rest.find(MARKER_OPEN) {
        let body = &rest[open + MARKER_OPEN.len_utf8()..];
        match marker_length(body) {
            Some(length) => {
                kept.push_str(&rest[..open]);
                rest = &body[length + MARKER_CLOSE.len_utf8()..];
            }
            None => {
                kept.push_str(&rest[..open + MARKER_OPEN.len_utf8()]);
                rest = body;
            }
        }
    }
    kept.push_str(rest);
    kept
}

/// The length of a marker's body at the start of `text` when `MARKER_CLOSE` follows it: the nonce's hex digits, an optional closing slash, then a site tag and index or an operand tag, site index, dot and position.
fn marker_length(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes[from..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let nonce = bytes.iter().take_while(|b| b.is_ascii_hexdigit()).count();
    if nonce != NONCE_DIGITS {
        return None;
    }
    let mut at = nonce + usize::from(bytes.get(nonce) == Some(&(CLOSING as u8)));
    let tag = *bytes.get(at)?;
    at += 1;
    let site = digits(at);
    if site == 0 {
        return None;
    }
    at += site;
    if tag == OPERAND_TAG as u8 {
        if bytes.get(at) != Some(&b'.') || digits(at + 1) == 0 {
            return None;
        }
        at += 1 + digits(at + 1);
    } else if tag != SITE_TAG as u8 {
        return None;
    }
    text[at..].starts_with(MARKER_CLOSE).then_some(at)
}

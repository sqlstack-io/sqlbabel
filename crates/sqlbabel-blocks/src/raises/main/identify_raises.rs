//! `identify_raises`: gives each raise waiting for an ID the ID of the expression it is in.

use sqlbabel_diagnostics::failures::constants::RAISE_ID_MARKER;

use crate::raises::_helpers::slots::{content_hash, content_id, raise_slots};
use crate::steps::constants::{MARKER_CLOSE, MARKER_OPEN};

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

/// `sql` without its step markers, whose nonces differ per conversion while the SQL left once they are stripped does not.
fn without_step_markers(sql: &str) -> String {
    let mut kept = String::with_capacity(sql.len());
    let mut rest = sql;
    while let Some(open) = rest.find(MARKER_OPEN) {
        kept.push_str(&rest[..open]);
        rest = rest[open..]
            .find(MARKER_CLOSE)
            .map_or("", |close| &rest[open + close + MARKER_CLOSE.len_utf8()..]);
    }
    kept.push_str(rest);
    kept
}

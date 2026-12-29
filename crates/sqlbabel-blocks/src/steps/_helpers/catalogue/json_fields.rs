//! Flat JSON with canonical unsigned integer spellings and distinct unescaped keys.

use std::collections::BTreeSet;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::JSON_FIELDS;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::JSON_FIELDS_ID;
use crate::steps::models::{ElementKind, ScalarOperand, TextColumn, TypedStep};

impl ScalarOperand {
    /// With no path arguments the case-insensitive variants also return the original key spelling.
    pub fn json_fields(
        self,
        name: &str,
        input: TextColumn<'_>,
        log: &ProvenanceLog,
    ) -> Option<String> {
        if self.kind != ElementKind::String
            || self.nullable
            || input.rows == 0
            || input.rows != input.values.len()
            || !input
                .values
                .iter()
                .all(|v| v.as_deref().is_some_and(flat_unsigned))
        {
            return None;
        }
        let operation = name.strip_suffix("CaseInsensitive").unwrap_or(name);
        let pattern = match operation {
            "JSONExtractArrayRaw" => r"[\[,](\d+)",
            "JSONExtractKeys" => r#""([A-Za-z0-9_]+)":"#,
            _ => return None,
        };
        let step = TypedStep {
            id: JSON_FIELDS_ID,
            block: JSON_FIELDS,
        };
        let key = format!("{name}(String,flat-uint64)->Array(String)");
        let (site, args) = step.open(vec![key], &[input.sql], log);
        let sql = format!("regexp_extract_all({},'{pattern}',1)", args[0]);
        Some(closed(site, &sql, log))
    }
}

/// Keep empty or invalid empty text distinct from a nested value or an overflowing number.
fn flat_unsigned(text: &str) -> bool {
    if matches!(text, "" | "[]" | "{}") {
        return true;
    }
    let object = text.starts_with('{');
    let body = if object {
        text.strip_prefix('{').and_then(|s| s.strip_suffix('}'))
    } else {
        text.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
    };
    let Some(body) = body else {
        return false;
    };
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    for item in body.split(',') {
        let digits = if object {
            let Some((key, digits)) = item.strip_prefix('"').and_then(|s| s.split_once("\":"))
            else {
                return false;
            };
            if key.is_empty()
                || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                || !keys.insert(key)
            {
                return false;
            }
            digits
        } else {
            item
        };
        if !digits.parse::<u64>().is_ok_and(|n| n.to_string() == digits) {
            return false;
        }
    }
    true
}

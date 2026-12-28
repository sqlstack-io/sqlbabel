//! Normalize only when decomposing one character at a time preserves canonical order.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::NORMALIZE_TEXT;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::NORMALIZE_TEXT_ID;
use crate::steps::models::{ElementKind, ScalarOperand, TextColumn, TypedStep};

impl ScalarOperand {
    /// The reader supplies Unicode decomposition, not precomputed row results.
    pub fn normalize_text(
        self,
        form: &str,
        input: TextColumn<'_>,
        decompose: fn(&str, bool) -> String,
        log: &ProvenanceLog,
    ) -> Option<String> {
        let TextColumn { sql, values, rows } = input;
        if self.kind != ElementKind::String || rows == 0 || rows != values.len() {
            return None;
        }
        let (compat, compose) = match form {
            "NFC" => (false, true),
            "NFD" => (false, false),
            "NFKC" => (true, true),
            "NFKD" => (true, false),
            _ => return None,
        };
        let domain = ('\u{1}'..='ÿ').chain('\u{300}'..='\u{36f}');
        let mut mappings: Vec<String> = Vec::new();
        for c in domain {
            let source = c.to_string();
            let target = decompose(&source, compat);
            if source != target {
                mappings.push(format!(
                    " WHEN {} THEN '{}'",
                    u32::from(c),
                    target.replace('\'', "''")
                ));
            }
        }
        for value in values {
            let Some(text) = value else {
                if !self.nullable {
                    return None;
                }
                continue;
            };
            let mut separate = String::new();
            for c in text.chars() {
                if !matches!(c, '\u{1}'..='ÿ' | '\u{300}'..='\u{36f}') {
                    return None;
                }
                separate.push_str(&decompose(&c.to_string(), compat));
            }
            if separate != decompose(text, compat) {
                return None;
            }
        }
        let family = self.family();
        let step = TypedStep {
            id: NORMALIZE_TEXT_ID,
            block: NORMALIZE_TEXT,
        };
        let (site, args) = step.open(
            vec![format!(
                "{form}({family},U+0001-00FF+0300-036F,ordered)->{family}"
            )],
            &[sql],
            log,
        );
        let mappings = mappings.concat();
        let sql = format!(
            "array_to_string(list_transform(string_split({},''), lambda c: CASE unicode(c){mappings} ELSE c END),'')",
            args[0]
        );
        let sql = if compose {
            format!("nfc_normalize({sql})")
        } else {
            sql
        };
        Some(closed(site, &sql, log))
    }
}

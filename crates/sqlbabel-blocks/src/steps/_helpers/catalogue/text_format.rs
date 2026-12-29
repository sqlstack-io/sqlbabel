//! Simple string substitution with no width, precision, positioning or escape syntax.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::TEXT_FORMAT;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{FORMAT_BYTE_LIMIT, TEXT_FORMAT_ID};
use crate::steps::models::{ElementKind, ScalarOperand, TextColumn, TypedStep};

impl ScalarOperand {
    /// One direct column followed by at most one literal field, with the template and literal bound to the proof.
    pub fn text_format(
        self,
        name: &str,
        input: TextColumn<'_>,
        literals: (&str, Option<&str>),
        log: &ProvenanceLog,
    ) -> Option<String> {
        let (template, extra) = literals;
        let marker = match name {
            "printf" => "%s",
            "format" => "{}",
            _ => return None,
        };
        let (prefix, rest) = template.split_once(marker)?;
        let (middle, suffix) = match extra {
            Some(_) => rest.split_once(marker)?,
            None => (rest, ""),
        };
        if self.kind != ElementKind::String
            || input.rows == 0
            || input.values.len() != input.rows
            || [prefix, middle, suffix]
                .iter()
                .any(|s| s.contains(['%', '{', '}', '\0', '\\']))
            || extra.is_some_and(|s| s.contains('\0'))
        {
            return None;
        }
        let fixed = prefix.len() + middle.len() + suffix.len() + extra.map_or(0, str::len);
        let available = FORMAT_BYTE_LIMIT.checked_sub(fixed)?;
        for value in input.values {
            match value {
                Some(text) if text.len() <= available && !text.contains('\0') => {}
                None if self.nullable => {}
                _ => return None,
            }
        }
        let family = self.family();
        let tail = extra.map_or_else(String::new, |s| format!(",literal={:02x?}", s.as_bytes()));
        let key = format!(
            "{name}({:02x?},{family}{tail})->{family}",
            template.as_bytes()
        );
        let step = TypedStep {
            id: TEXT_FORMAT_ID,
            block: TEXT_FORMAT,
        };
        let (site, args) = step.open(vec![key], &[input.sql], log);
        let after = format!("{middle}{}{suffix}", extra.unwrap_or_default());
        let sql = format!(
            "('{}' || {} || '{}')",
            prefix.replace('\'', "''"),
            args[0],
            after.replace('\'', "''")
        );
        Some(closed(site, &sql, log))
    }
}

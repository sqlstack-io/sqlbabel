//! Tokenizers and separators differ on punctuation, control bytes and empty fields.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::TEXT_SPLIT;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{REVERSE_BY_SEPARATOR, SPLIT_BY_CHAR, TEXT_SPLIT_ID};
use crate::steps::models::{ElementKind, ScalarOperand, SplitOption, TypedStep};

impl ScalarOperand {
    /// Reverse returns text; the tokenizers return ordered, non-null arrays of non-null strings.
    pub fn text_split(
        self,
        name: &str,
        input: &str,
        option: SplitOption<'_>,
        log: &ProvenanceLog,
    ) -> Option<(String, bool)> {
        let reverse = name == REVERSE_BY_SEPARATOR;
        if self.kind != ElementKind::String || self.nullable && !reverse {
            return None;
        }
        let mode = match &option {
            SplitOption::Omitted => "omitted".to_owned(),
            SplitOption::Size(n) => format!("size={n}"),
            SplitOption::Text(text) => format!("bytes={:02x?}", text.as_bytes()),
        };
        let pattern = match (name, option) {
            ("alphaTokens" | "splitByAlpha", SplitOption::Omitted) => "[A-Za-z]+",
            ("splitByWhitespace", SplitOption::Omitted) => r"[^\x09-\x0d\x20]+",
            ("splitByNonAlpha", SplitOption::Omitted) => {
                r"[^\x09-\x0d\x20-\x2f\x3a-\x40\x5b-\x60\x7b-\x7d]+"
            }
            ("tokens", SplitOption::Text("splitByNonAlpha")) => {
                r"[^\x00-\x2f\x3a-\x40\x5b-\x60\x7b-\x7f]+"
            }
            ("ngrams", SplitOption::Size(1)) => "(?s).",
            (REVERSE_BY_SEPARATOR, SplitOption::Omitted) => "",
            ("splitByString" | SPLIT_BY_CHAR, SplitOption::Text(delimiter))
                if !delimiter.is_empty()
                    && !delimiter.contains('\0')
                    && (name != SPLIT_BY_CHAR || delimiter.len() == 1) =>
            {
                delimiter
            }
            _ => return None,
        };
        let family = self.family();
        let result = if reverse { &family } else { "Array(String)" };
        let step = TypedStep {
            id: TEXT_SPLIT_ID,
            block: TEXT_SPLIT,
        };
        let (site, args) = step.open(
            vec![format!("{name}({family},{mode})->{result}")],
            &[input],
            log,
        );
        let x = &args[0];
        let sql = match name {
            REVERSE_BY_SEPARATOR => {
                format!("array_to_string(list_reverse(string_split({x},'.')),'.')")
            }
            "splitByString" | SPLIT_BY_CHAR => {
                format!("string_split({x},'{}')", pattern.replace('\'', "''"))
            }
            _ => format!("regexp_extract_all({x},'{pattern}')"),
        };
        Some((closed(site, &sql, log), reverse))
    }
}

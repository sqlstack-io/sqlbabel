//! `guarded_pattern`: a REGEXP pattern from a column, raising outside the recorded syntax.

use sqlbabel_diagnostics::failures::constants::INVALID_REGULAR_EXPRESSION;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::raises::main::raised::raised;
use crate::text::constants::{GUARDED_PATTERN, RECORDED_PATTERN_SYNTAX, REGEXP_PATTERN_SYNTAX};

/// The pattern `sql` behind the inline `flags`, raising for syntax no recording shows read alike.
pub fn guarded_pattern(sql: &str, flags: &str, log: &ProvenanceLog) -> String {
    log.building_block(GUARDED_PATTERN);
    let value = if flags.is_empty() {
        "p".to_owned()
    } else {
        format!("'{flags}' || p")
    };
    format!(
        "list_transform([{sql}], lambda p: CASE WHEN p IS NULL OR regexp_full_match(p,'{}') THEN {value} \
         WHEN regexp_matches(p,'^[+*?]|^\\w*\\[$') THEN {} ELSE {} END)[1]",
        RECORDED_PATTERN_SYNTAX.replace('\'', "''"),
        raised(&tagged_message(
            INVALID_REGULAR_EXPRESSION,
            "Invalid pattern"
        )),
        raised(&format!("{REGEXP_PATTERN_SYNTAX}: unsupported pattern"))
    )
}

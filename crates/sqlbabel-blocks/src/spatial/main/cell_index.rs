//! Interpret hexadecimal text or a checked integer as a cell index.

use crate::raises::main::raised::raised;

/// Only numeric input carries an overflow error.
pub fn cell_index(sql: &str, overflow: Option<&str>) -> String {
    if let Some(overflow) = overflow {
        format!(
            "list_transform([{sql}], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL \
            THEN {overflow} ELSE try_cast(n AS BIGINT) END)[1]"
        )
    } else {
        let guard = raised("Expected a canonical H3 cell spelling");
        format!(
            "list_transform([{sql}], lambda s: CASE WHEN s IS NULL THEN NULL \
            WHEN length(s) < 15 THEN 0 WHEN regexp_full_match(s,'[0-9a-fA-F]{{15}}') \
            THEN ('0x' || s)::BIGINT ELSE {guard} END)[1]"
        )
    }
}

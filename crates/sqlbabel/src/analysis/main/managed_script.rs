//! A downstream-only leaf has no automatic refreshes in an isolated script.

use crate::analysis::_helpers::snowflake_conversion::script_words;
use crate::analysis::_helpers::snowflake_models::{
    dynamic_script, hybrid_script, lifecycle_script, masked_read, relation_script,
};

pub(crate) fn managed_script(
    sql: &str,
    count: usize,
    ignore_case: bool,
) -> Option<(Vec<String>, Vec<String>)> {
    let tokens = script_words(sql)?;
    let words = tokens.iter().map(String::as_str).collect::<Vec<_>>();
    if words.starts_with(&["CREATE", "MASKING", "POLICY"]) {
        return masked_read(&words, count);
    }
    if ignore_case && words.contains(&"->>") {
        return None;
    }
    if words.starts_with(&["CREATE", "HYBRID", "TABLE"]) {
        return hybrid_script(&words, count);
    }
    if words.contains(&"PRIMARY") {
        return relation_script(&words, count);
    }
    if words.contains(&"POLICY_REFERENCES") {
        return lifecycle_script(&words, count);
    }
    let mut notes: Vec<String> = Vec::new();
    if words.contains(&"SYSTEM$GET_TAG") {
        notes.push(
            "Only the final direct tag value is returned. No tag or policy is installed in DuckDB."
                .to_owned(),
        );
    }
    if words.contains(&"SWAP") {
        notes.push("Run in a fresh database. The original snapshot and its clone exchange names atomically. Only the original can refresh explicitly.".to_owned());
    }
    if words.contains(&"->>") {
        notes.push("Run the whole script in a fresh database. Metadata reads describe the isolated downstream table. No background scheduler runs in DuckDB.".to_owned());
    }
    dynamic_script(&words, count).map(|sql| (sql, notes))
}

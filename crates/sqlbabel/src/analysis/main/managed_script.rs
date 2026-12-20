//! A downstream-only leaf has no automatic refreshes in an isolated script.

use crate::analysis::_helpers::snowflake_conversion::script_words;
use crate::analysis::_helpers::snowflake_models::{
    dynamic_script, lifecycle_script, masked_read, relation_tags,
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
    if words.contains(&"SYSTEM$GET_TAG") {
        return relation_tags(&words, count);
    }
    if words.contains(&"POLICY_REFERENCES") {
        return lifecycle_script(&words, count);
    }
    let mut notes: Vec<String> = Vec::new();
    if words.contains(&"->>") {
        if ignore_case {
            return None;
        }
        notes.push("Run the whole script in a fresh database. Metadata reads describe the isolated downstream table. No background scheduler runs in DuckDB.".to_owned());
    }
    dynamic_script(&words, count).map(|sql| (sql, notes))
}

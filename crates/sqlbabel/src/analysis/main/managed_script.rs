//! A downstream-only leaf has no automatic refreshes in an isolated script.

use crate::analysis::_helpers::snowflake::constraints::constraint_script;
use crate::analysis::_helpers::snowflake::conversion::script_words;
use crate::analysis::_helpers::snowflake::formats::object_read;
use crate::analysis::_helpers::snowflake::objects::{
    filtered_read, masked_read, projection_snapshots,
};
use crate::analysis::_helpers::snowflake::tables::{
    dynamic_script, lifecycle_script, relation_script, template_script,
};

pub(crate) fn managed_script(
    sql: &str,
    count: usize,
    ignore_case: bool,
) -> Option<(Vec<String>, Vec<String>)> {
    if !ignore_case
        && (sql.contains("->>")
            || sql.contains("INFER_SCHEMA(")
            || sql.contains("EXECUTE IMMEDIATE FROM @")
            || sql.contains("INFORMATION_SCHEMA.POLICY_REFERENCES("))
        && let Some(result) = object_read(sql, count)
    {
        return Some(result);
    }
    let tokens = script_words(sql)?;
    let words = tokens.iter().map(String::as_str).collect::<Vec<_>>();
    if words.contains(&"CONSTRAINT") || words.windows(2).any(|step| step == ["FILE", "FORMAT"]) {
        return declarations(sql, &words, count);
    }
    if words.starts_with(&["CREATE", "TABLE"]) && words.contains(&"TEMPLATE") {
        return Some((template_script(&words).filter(|sql| sql.len() == count)?, vec!["Use a fresh database. The supplied template defines both numeric columns. No stage is read.".to_owned()]));
    }
    if words.starts_with(&["CREATE", "MASKING", "POLICY"]) {
        return masked_read(&words, count).or_else(|| filtered_read(sql, count));
    }
    if matches!(
        words.as_slice(),
        [
            "CREATE",
            "TRANSIENT",
            "TABLE",
            _,
            "AS",
            "SELECT",
            "COLUMN1",
            ..
        ]
    ) {
        return projection_snapshots(&words, count);
    }
    if ignore_case && words.contains(&"->>") {
        return None;
    }
    if words.contains(&"PRIMARY") {
        return relation_script(&words, count);
    }
    if words.contains(&"POLICY_REFERENCES") {
        return lifecycle_script(&words, count);
    }
    let statements = dynamic_script(&words, count)?;
    Some((statements, dynamic_notes(&words)))
}

fn dynamic_notes(words: &[&str]) -> Vec<String> {
    let mut notes: Vec<String> = Vec::new();
    if words
        .windows(3)
        .any(|w| w == ["CREATE", "MATERIALIZED", "VIEW"])
    {
        notes.push("Run in a fresh database. DuckDB uses an ordinary view for the immediate read. It does not store or refresh the result.".to_owned());
    }
    if words.contains(&"CURRENT_WAREHOUSE") {
        notes.push("Run in a fresh database. DuckDB creates a snapshot with no background refresh. The warehouse variable is local to the source script and is not set in DuckDB.".to_owned());
    }
    if words.contains(&"INITIALIZATION_WAREHOUSE")
        || words.contains(&"DATA_RETENTION_TIME_IN_DAYS")
        || words.windows(3).any(|w| w == ["CREATE", "OR", "ALTER"])
    {
        notes.push("Use a fresh database. CREATE OR ALTER only creates a new snapshot. DuckDB has no initialization warehouse or retention policy. An immediate DROP and UNDROP pair keeps the snapshot in place.".to_owned());
    }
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
    notes
}

fn declarations(sql: &str, words: &[&str], count: usize) -> Option<(Vec<String>, Vec<String>)> {
    if words.contains(&"CONSTRAINT") {
        return Some((constraint_script(words, count)?, vec!["Run in a fresh database. Named primary and unique keys are informational. Read their columns in _sqlbabel.declared_keys. DuckDB does not enforce them.".to_owned()]));
    }
    let statements =
        crate::analysis::_helpers::snowflake::formats::format_script(sql, words, count)?;
    Some((statements, vec!["Run in a fresh database. Named formats live in _sqlbabel.file_formats. Only CSV loads from this script's stage read these settings. JSON declarations describe metadata only.".to_owned()]))
}

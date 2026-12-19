//! A caller-supplied snapshot of the files registered for one external table.

use crate::analysis::_helpers::snowflake_conversion::{
    external_columns, external_identifier, external_name,
};
use sqlbabel_syntax::Dialect;
use sqlbabel_syntax_snowflake::tokenize;
use sqlbabel_tokenize::TokenKind;
use std::path::Path;

/// A stage name is never itself a filesystem path. Only the caller may supply one.
pub(crate) fn external_view(sql: &str, binding: &str) -> Option<String> {
    let (stage, path) = binding.split_once('=')?;
    if !Path::new(path).is_absolute()
        || !path.ends_with(".parquet")
        || path.contains(['*', '?', '[', ']', '\\', '\0', '\n', '\r'])
    {
        return None;
    }
    let upper = sql.to_ascii_uppercase();
    let Ok(tokens) = tokenize(&upper, Dialect::Snowflake) else {
        return None;
    };
    let words = tokens
        .iter()
        .filter(|t| matches!(t.kind, TokenKind::Significant(_)))
        .map(|t| t.text(&upper))
        .collect::<Vec<_>>();
    let words = words.strip_suffix(&[";"]).unwrap_or(&words);
    snapshot_view(words, stage, path)
}

fn snapshot_view(words: &[&str], stage: &str, path: &str) -> Option<String> {
    let rest = words.strip_prefix(&["CREATE", "EXTERNAL", "TABLE"])?;
    let start = rest.iter().position(|w| matches!(*w, "(" | "USING"))?;
    let table = external_name(&rest[..start])?;
    let (definition, location) = rest[start..].split_at(
        rest[start..]
            .windows(2)
            .position(|w| w == ["LOCATION", "="])?,
    );
    let end = location
        .iter()
        .position(|w| matches!(*w, "REFRESH_ON_CREATE" | "PARTITION_TYPE" | "FILE_FORMAT"))?;
    let parts = location.get(2..end)?;
    let [first, tail @ ..] = parts else {
        return None;
    };
    if !external_identifier(first.strip_prefix('@')?)
        || !matches!(tail, [] | [".", _] | [".", _, ".", _])
        || !tail
            .iter()
            .skip(1)
            .step_by(2)
            .all(|part| external_identifier(part))
        || !stage.eq_ignore_ascii_case(&parts.concat())
    {
        return None;
    }
    let (projection, hive) = read_projection(definition, &location[end..], (stage, path))?;
    let file = path.replace('\'', "''");
    Some(format!(
        "CREATE VIEW {table} AS SELECT {projection} FROM read_parquet('{file}', hive_partitioning = {hive}, hive_types_autocast = false)"
    ))
}

fn read_projection(
    definition: &[&str],
    options: &[&str],
    (stage, path): (&str, &str),
) -> Option<(String, bool)> {
    match options {
        [
            "REFRESH_ON_CREATE",
            "=",
            "FALSE",
            "AUTO_REFRESH",
            "=",
            "FALSE",
            "FILE_FORMAT",
            "=",
            "(",
            "TYPE",
            "=",
            "PARQUET",
            ")",
        ] => Some((external_columns(definition, None)?, false)),
        [
            "PARTITION_TYPE",
            "=",
            "USER_SPECIFIED",
            "FILE_FORMAT",
            "=",
            "(",
            "TYPE",
            "=",
            "PARQUET",
            ")",
        ] => {
            let [fields @ .., "PARTITION", "BY", "(", key, ")"] = definition else {
                return None;
            };
            let mut parts = path.split('/').filter_map(|part| part.split_once('='));
            let (label, value) = parts.next()?;
            if !label.eq_ignore_ascii_case(key)
                || !external_identifier(value)
                || value.eq_ignore_ascii_case("null")
                || parts.next().is_some()
            {
                return None;
            }
            Some((external_columns(fields, Some(key))?, true))
        }
        [
            "FILE_FORMAT",
            "=",
            "(",
            "TYPE",
            "=",
            "PARQUET",
            ")",
            "AUTO_REFRESH",
            "=",
            "FALSE",
        ] => {
            let [
                "USING",
                "TEMPLATE",
                "(",
                "SELECT",
                "ARRAY_AGG",
                "(",
                "OBJECT_CONSTRUCT",
                "(",
                "*",
                ")",
                ")",
                "FROM",
                "TABLE",
                "(",
                "INFER_SCHEMA",
                "(",
                "LOCATION",
                "=>",
                source,
                ",",
                "FILE_FORMAT",
                "=>",
                format,
                ")",
                ")",
                ")",
            ] = definition
            else {
                return None;
            };
            if !source.eq_ignore_ascii_case(&format!("'{stage}'"))
                || !format
                    .strip_prefix('\'')?
                    .strip_suffix('\'')?
                    .split('.')
                    .all(external_identifier)
            {
                return None;
            }
            Some(("*".to_owned(), false))
        }
        _ => None,
    }
}

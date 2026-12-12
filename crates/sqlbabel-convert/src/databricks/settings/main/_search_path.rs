//! The search path a `SET PATH` value names.

use serde_json::Value;

use crate::databricks::conversion::models::SearchPath;
use crate::databricks::settings::constants::SEARCH_PATHS;

/// The search path SEARCH_PATHS names by the words the `SET PATH` value `value` lists, compared without case; `None` for any other value.
pub(in crate::databricks) fn search_path_named(value: &Value) -> Option<SearchPath> {
    let parts = value.pointer("/tuple/expressions")?.as_array()?;
    let mut words: Vec<&str> = Vec::with_capacity(parts.len());
    for part in parts {
        words.push(part.pointer("/var/this")?.as_str()?);
    }
    SEARCH_PATHS
        .iter()
        .find(|(named, _)| same_words(named, &words))
        .map(|(_, path)| *path)
}

/// Whether `named` and `words` hold the same words in order, compared without case.
fn same_words(named: &[&str], words: &[&str]) -> bool {
    named.len() == words.len()
        && named
            .iter()
            .zip(words)
            .all(|(named, word)| named.eq_ignore_ascii_case(word))
}

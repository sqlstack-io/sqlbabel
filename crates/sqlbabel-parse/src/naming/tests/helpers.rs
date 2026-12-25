use serde_json::Value;

/// The words of one of a probe fixture's lists, such as `refused`.
pub(crate) fn words<'fixture>(fixture: &'fixture Value, list: &str) -> Vec<&'fixture str> {
    fixture[list]
        .as_array()
        .expect("a word list")
        .iter()
        .filter_map(Value::as_str)
        .collect()
}

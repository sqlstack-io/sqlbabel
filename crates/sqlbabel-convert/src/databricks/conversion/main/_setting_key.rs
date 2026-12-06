//! The key of a Databricks SET's setting, shared by conversion and the measure that links statements to forms.

use serde_json::Value;

use crate::databricks::statement_keys::constants::SETTING_KEYS;

/// The key of the setting a SET item's `name` names, `QUERY_TAGS[key]` by its tag setting, when it is a form of its own.
pub(crate) fn setting_key(name: &Value) -> Option<&'static str> {
    let named = name
        .pointer("/subscript/this/identifier/name")
        .or_else(|| name.pointer("/identifier/name"))
        .and_then(Value::as_str)?;
    SETTING_KEYS
        .iter()
        .find(|(setting, _)| setting.eq_ignore_ascii_case(named))
        .map(|(_, key)| *key)
}

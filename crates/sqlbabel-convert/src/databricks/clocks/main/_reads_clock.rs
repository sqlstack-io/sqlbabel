//! `reads_clock`: whether a parsed tree calls a clock function.

use serde_json::Value;

use crate::databricks::clocks::constants::CLOCK_NAMES;
use crate::databricks::conversion::constants::FUNCTION_KIND;

/// Whether `node`, a parsed tree as JSON, calls a clock function anywhere in it.
pub(crate) fn reads_clock(node: &Value) -> bool {
    match node {
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| (key == FUNCTION_KIND && names_clock(value)) || reads_clock(value)),
        Value::Array(items) => items.iter().any(reads_clock),
        _ => false,
    }
}

/// Whether a function node's payload names a clock function.
fn names_clock(payload: &Value) -> bool {
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    CLOCK_NAMES.contains(&name.to_ascii_uppercase().as_str())
}

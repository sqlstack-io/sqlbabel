//! The keys of a Databricks effect statement: which documented statement form it is, read from its tree, where one statement node covers several forms. Conversion names a refusal of the whole statement by its first key, and the measure links the statement to its forms by all of them.

use serde_json::Value;

use crate::databricks::conversion::_helpers::effects::statement_forms::{
    alter_table_keys, copy_key, create_table_keys, insert_keys, keyed, scripting_key, set_keys,
    utility_key,
};
use crate::databricks::statement_keys::constants::{
    ALTER_SCHEMA_KEYS, CREATE_FUNCTION_CLASS_KEY, CREATE_SCHEMA_KEYS, DESCRIBE_KEYS,
    DROP_SCHEMA_KEYS, SHOW_KEYS, UNDROP_KEYS, USE_KEYS,
};

/// The statement-form keys of one Databricks statement, as its tree serialises: the statement's own key first.
pub fn statement_keys(tree: &Value) -> Vec<&'static str> {
    let Some((kind, payload)) = tree.as_object().and_then(|node| node.iter().next()) else {
        return Vec::new();
    };
    match kind.as_str() {
        "create_table" => create_table_keys(payload),
        "alter_table" => alter_table_keys(payload),
        "insert" => insert_keys(payload),
        "utility_statement" => utility_key(payload).into_iter().collect(),
        "set_statement" => set_keys(payload),
        "create_schema" => keyed(payload, "keyword", CREATE_SCHEMA_KEYS)
            .into_iter()
            .collect(),
        "drop_schema" => keyed(payload, "keyword", DROP_SCHEMA_KEYS)
            .into_iter()
            .collect(),
        "alter_object" => keyed(payload, "kind", ALTER_SCHEMA_KEYS)
            .into_iter()
            .collect(),
        "show" => keyed(payload, "this", SHOW_KEYS).into_iter().collect(),
        "describe" => keyed(payload, "kind", DESCRIBE_KEYS).into_iter().collect(),
        "use" => keyed(payload, "kind", USE_KEYS).into_iter().collect(),
        "undrop" => keyed(payload, "kind", UNDROP_KEYS).into_iter().collect(),
        "copy" => copy_key(payload).into_iter().collect(),
        "scripting_block" => vec![scripting_key(payload)],
        "create_function" if payload.get("has_parens") == Some(&Value::Bool(false)) => {
            vec![CREATE_FUNCTION_CLASS_KEY]
        }
        _ => Vec::new(),
    }
}

//! The keys of a Databricks effect statement: which documented statement form it is, read from its tree, where one statement node covers several forms. Conversion names a refusal of the whole statement by its first key, and the measure links the statement to its forms by all of them.

use serde_json::Value;

use crate::databricks::conversion::_helpers::effects::statement_forms::{
    alter_table_keys, create_table_keys, insert_keys, set_keys, utility_key,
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
        _ => Vec::new(),
    }
}

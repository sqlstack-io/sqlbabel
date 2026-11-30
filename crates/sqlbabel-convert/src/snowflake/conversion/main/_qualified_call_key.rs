//! `qualified_call_key`: the schema function a call written with its schema, and maybe database, names.

use serde_json::{Map, Value};
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::schemas::constants::{
    FULL_NAME_PARTS, RELATION_KEY_SEPARATOR, SCHEMA_NAME_PARTS,
};
use sqlbabel_semantics::schemas::main::function_key::function_key;
use sqlbabel_semantics::snowflake::typing::types::Schema;

use crate::snowflake::conversion::_helpers::support::tree::{identifier_name, node_kind};

/// A qualified call's written name, such as `ANALYTICS.DEV.SHOUT`, and the schema function it names, the session's database completing a two-part name; none unless it is written as two or three names.
pub(in crate::snowflake) fn qualified_call_key(
    call: &Map<String, Value>,
    (schema, current_database): (&Schema, Option<&String>),
) -> Option<(String, Result<String, Refusal>)> {
    let mut parts: Vec<String> = qualifier(call.get("this")?)?;
    parts.push(call.get("method").and_then(identifier_name)?);
    if !(SCHEMA_NAME_PARTS..=FULL_NAME_PARTS).contains(&parts.len()) {
        return None;
    }
    let written = parts.join(RELATION_KEY_SEPARATOR);
    if let (SCHEMA_NAME_PARTS, Some(database)) = (parts.len(), current_database) {
        parts.insert(0, database.clone());
    }
    Some((written, function_key(&parts, schema)))
}

/// The resolved names of a call's qualifier written as a name, such as `analytics.dev`; none for any other expression.
fn qualifier(this: &Value) -> Option<Vec<String>> {
    match node_kind(this)? {
        ("column", column) => {
            let mut names: Vec<String> = column
                .get("table")
                .and_then(identifier_name)
                .into_iter()
                .collect();
            names.push(column.get("name").and_then(identifier_name)?);
            Some(names)
        }
        ("identifier", identifier) => Some(vec![identifier_name(identifier)?]),
        _ => None,
    }
}

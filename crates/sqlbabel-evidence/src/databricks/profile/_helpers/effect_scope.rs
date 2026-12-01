//! The scope of a Databricks effect case: every statement it runs is one the allow-list names, names only objects of the schema it runs in, and calls only functions the allow-list names.

use serde_json::Value;

use crate::cases::models::CaseDefinition;
use crate::databricks::profile::constants::{
    ALTER_TABLE_ACTIONS, ALTER_VIEW_ACTIONS, CALL_NODES, COMMENT_KINDS, EFFECT_FUNCTIONS,
    EFFECT_SETTINGS, EFFECT_STATEMENTS, EFFECT_UTILITIES, FORMAT_PROPERTY, SET_NODE, TABLE_FORMAT,
    TABLE_PROPERTIES, UTILITY_NODE,
};

/// Why `case`'s setup, statements or probes could reach outside the one schema it runs in, each statement read with the Databricks parser.
pub(crate) fn effect_scope_problems(label: &str, case: &CaseDefinition) -> Vec<String> {
    let Some(effect) = &case.effect else {
        return Vec::new();
    };
    let mut problems: Vec<String> = Vec::new();
    for statement in case.setup.iter().chain(&effect.statements) {
        match sqlbabel_syntax_databricks::parse_strict(statement) {
            Ok(parsed) if parsed.statements.len() == 1 && parsed.gaps.is_empty() => {
                let tree = serde_json::to_value(&parsed.statements[0]).unwrap_or_default();
                if let Some(reason) = statement_problem(&tree).or_else(|| reach_problem(&tree)) {
                    problems.push(format!("{label}: `{statement}` {reason}"));
                }
            }
            Ok(_) => problems.push(format!(
                "{label}: the Databricks parser does not read `{statement}` as one whole statement"
            )),
            Err(error) => problems.push(format!(
                "{label}: the Databricks parser cannot read `{statement}`: {error:?}"
            )),
        }
    }
    for table in effect
        .state
        .iter()
        .filter_map(|probe| probe.table.as_deref())
        .filter(|table| table.contains('.'))
    {
        problems.push(format!(
            "{label}: the probe of `{table}` names a schema, where an effect case reads only the one it runs in"
        ));
    }
    problems
}

/// Why a statement is outside the allow-list, if it is.
fn statement_problem(tree: &Value) -> Option<String> {
    let (kind, payload) = tree.as_object()?.iter().next()?;
    let keywords = payload
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let allowed = match kind.as_str() {
        UTILITY_NODE => EFFECT_UTILITIES.contains(&keywords),
        SET_NODE => setting_allowed(payload),
        "create_table" => properties_allowed(payload),
        "comment" => COMMENT_KINDS.contains(&keywords),
        "insert" => payload.get("directory").is_none_or(Value::is_null),
        "alter_table" => actions_allowed(payload, ALTER_TABLE_ACTIONS),
        "alter_view" => actions_allowed(payload, ALTER_VIEW_ACTIONS),
        kind => EFFECT_STATEMENTS.contains(&kind),
    };
    match (allowed, kind.as_str()) {
        (true, _) => None,
        (false, UTILITY_NODE) => Some(format!("is {keywords}, which an effect case may not run")),
        (false, SET_NODE) => {
            Some("sets something other than the time zone or a session variable".to_owned())
        }
        (false, "create_table") => Some(
            "creates a table with a location, or a format other than Delta, which reaches files outside the case"
                .to_owned(),
        ),
        (false, "comment") => Some(format!("comments on a {keywords}, outside the case's tables")),
        (false, "insert") => Some("writes files to a directory outside the case".to_owned()),
        (false, "alter_table" | "alter_view") => Some(
            "runs an action other than changing columns, the name, properties, keys or the query, which may reach outside the case"
                .to_owned(),
        ),
        (false, kind) => Some(format!("is a {kind} statement, which an effect case may not run")),
    }
}

/// Whether every action of an `ALTER TABLE` or `ALTER VIEW` is one `allowed` names.
fn actions_allowed(payload: &Value, allowed: &[&str]) -> bool {
    let actions: &[Value] = payload
        .get("actions")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    actions.iter().all(|action| {
        action
            .as_object()
            .and_then(|fields| fields.keys().next())
            .is_some_and(|name| allowed.contains(&name.as_str()))
    })
}

/// Whether every item of a `SET` sets the time zone or a session variable.
fn setting_allowed(payload: &Value) -> bool {
    let items: &[Value] = payload
        .get("items")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let allowed = |item: &Value| {
        item.get("kind").is_some_and(|kind| !kind.is_null())
            || item
                .pointer("/name/identifier/name")
                .and_then(Value::as_str)
                .is_some_and(|name| {
                    EFFECT_SETTINGS
                        .iter()
                        .any(|setting| setting.eq_ignore_ascii_case(name))
                })
    };
    !items.is_empty() && items.iter().all(allowed)
}

/// Whether `CREATE TABLE` carries only properties of a Delta table the case's schema holds.
fn properties_allowed(payload: &Value) -> bool {
    let properties: &[Value] = payload
        .get("properties")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    properties.iter().all(property_allowed)
}

/// Whether one `CREATE TABLE` property is one the allow-list names, a file format only Delta's.
fn property_allowed(property: &Value) -> bool {
    let Some(fields) = property.as_object() else {
        return false;
    };
    fields.iter().all(|(kind, value)| {
        TABLE_PROPERTIES.contains(&kind.as_str())
            && (kind != FORMAT_PROPERTY
                || value
                    .pointer("/this/identifier/name")
                    .and_then(Value::as_str)
                    .is_some_and(|format| format.eq_ignore_ascii_case(TABLE_FORMAT)))
    })
}

/// Why a statement reaches outside the case, if it does: a name qualified by a catalog or a schema, a relation's `WITH (options)`, or a call the allow-list does not name.
fn reach_problem(tree: &Value) -> Option<String> {
    match tree {
        Value::Array(items) => items.iter().find_map(reach_problem),
        Value::Object(fields) => {
            if fields
                .get("table")
                .and_then(|table| table.get("options"))
                .and_then(Value::as_array)
                .is_some_and(|options| !options.is_empty())
            {
                return Some(
                    "passes options to a relation, which no page documents as leaving what it reads or writes unchanged"
                        .to_owned(),
                );
            }
            if fields
                .get("catalog")
                .is_some_and(|catalog| !catalog.is_null())
            {
                return Some("names an object of a catalog".to_owned());
            }
            if let Some(schema) = fields
                .get("schema")
                .and_then(|schema| schema.get("name"))
                .and_then(Value::as_str)
            {
                return Some(format!(
                    "names schema `{schema}`, where an effect case names only objects of the one it runs in"
                ));
            }
            if let Some(name) = CALL_NODES
                .iter()
                .find_map(|node| fields.get(*node))
                .map(|call| {
                    call.get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                })
                .filter(|name| !EFFECT_FUNCTIONS.contains(&name.as_str()))
            {
                return Some(format!("calls `{name}`, which no effect case may call"));
            }
            fields.values().find_map(reach_problem)
        }
        _ => None,
    }
}

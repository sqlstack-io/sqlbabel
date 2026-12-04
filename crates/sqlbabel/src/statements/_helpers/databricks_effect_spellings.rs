//! The keys of a Databricks effect case's statements: which documented statement form each one is, read from its tree, where one statement node covers several forms.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_convert::databricks::conversion::constants::{
    EXECUTE_IMMEDIATE, PARTITION_SPEC_KEY, REFRESH_FUNCTION_KEY,
};
use sqlbabel_convert::databricks::conversion::main::setting_key::setting_key;
use sqlbabel_syntax::Expression;

use crate::statements::constants::SPELLING;

/// The `CREATE TABLE` properties that are forms of their own, by the parser's node, and their keys.
const TABLE_PROPERTY_KEYS: &[(&str, &str)] = &[
    ("partitioned_by_property", "stmt_partitioned_by"),
    ("cluster_by_columns_property", "stmt_cluster_by"),
    ("properties", "stmt_tblproperties"),
];
/// The `ALTER TABLE` actions by the parser's name, and their keys; adding, dropping and altering columns are keyed by their spelling.
const ALTER_TABLE_KEYS: &[(&str, &str)] = &[
    ("RenameColumn", "stmt_alter_table_rename_column"),
    ("RenameTable", "stmt_alter_table_rename_to"),
    ("SetTableProperties", "stmt_set_tblproperties"),
    ("UnsetTableProperties", "stmt_unset_tblproperties"),
    ("AddConstraint", "stmt_alter_table_add_constraint"),
    ("DropConstraint", "stmt_alter_table_drop_constraint"),
];
/// The utility statements by the parser's kind, and their keys.
const UTILITY_KEYS: &[(&str, &str)] = &[
    ("BEGIN TRANSACTION", "stmt_begin"),
    ("BEGIN WORK", "stmt_begin"),
    ("COMMIT", "stmt_commit"),
    ("ROLLBACK", "stmt_rollback"),
    ("DROP TEMPORARY VARIABLE", "stmt_drop_variable"),
    (EXECUTE_IMMEDIATE, "stmt_execute_immediate"),
    ("ANALYZE TABLE", "stmt_analyze_table"),
    ("REFRESH TABLE", "stmt_refresh_table"),
    ("REFRESH FUNCTION", REFRESH_FUNCTION_KEY),
];
/// The keyword of `CHANGE COLUMN`, a form apart from `ALTER COLUMN`.
const CHANGE_KEYWORD: &str = "CHANGE";
/// The keyword `DEFAULT` in a value's place, as the parser writes it.
const DEFAULT_KEYWORD: &str = "default_keyword";

/// The statement-form keys of one statement of a Databricks effect case.
pub(crate) fn databricks_effect_spellings(statement: &Expression) -> BTreeSet<String> {
    let tree = serde_json::to_value(statement).unwrap_or_default();
    let Some((kind, payload)) = tree.as_object().and_then(|node| node.iter().next()) else {
        return BTreeSet::new();
    };
    let keys: Vec<&'static str> = match kind.as_str() {
        "create_table" => create_table_keys(payload),
        "alter_table" => alter_table_keys(payload),
        "insert" => insert_keys(payload),
        "utility_statement" => utility_key(payload).into_iter().collect(),
        "set_statement" => set_keys(payload),
        _ => Vec::new(),
    };
    keys.into_iter()
        .map(|key| format!("{SPELLING}{key}"))
        .collect()
}

/// The keys of `CREATE TABLE`: `CLONE`, `LIKE` or the table itself, and each property that is a form of its own.
fn create_table_keys(payload: &Value) -> Vec<&'static str> {
    let constraints: &[Value] = items(payload, "constraints");
    let cloned = payload
        .get("clone_source")
        .is_some_and(|source| !source.is_null());
    let replaced = payload.get("or_replace").and_then(Value::as_bool) == Some(true);
    let liked = constraints
        .iter()
        .any(|constraint| constraint.get("Like").is_some());
    let mut keys: Vec<&'static str> = vec![match (cloned, replaced, liked) {
        (true, true, _) => "stmt_replace_table_clone",
        (true, false, _) => "stmt_create_table_clone",
        (false, _, true) => "stmt_create_table_like",
        (false, _, false) => "stmt_create_table",
    }];
    if constraints
        .iter()
        .any(|constraint| constraint.get("PrimaryKey").is_some())
    {
        keys.push("stmt_table_constraint");
    }
    for property in items(payload, "properties") {
        keys.extend(
            TABLE_PROPERTY_KEYS
                .iter()
                .filter(|(node, _)| property.get(*node).is_some())
                .map(|(_, key)| *key),
        );
    }
    keys
}

/// The keys of `ALTER TABLE`'s actions; a parenthesized column list, as in `ADD COLUMNS (...)` or `DROP COLUMNS (...)`, is a form apart from one bare column.
fn alter_table_keys(payload: &Value) -> Vec<&'static str> {
    let listed = payload
        .get("columns_parenthesized")
        .and_then(Value::as_bool)
        == Some(true);
    let mut keys: Vec<&'static str> = Vec::new();
    for action in items(payload, "actions") {
        let Some((name, body)) = action.as_object().and_then(|action| action.iter().next()) else {
            continue;
        };
        let changed = body.get("keyword").and_then(Value::as_str) == Some(CHANGE_KEYWORD);
        let key = match (name.as_str(), listed) {
            ("AddColumn", true) => Some("stmt_alter_table_add_columns"),
            ("AddColumn", false) => Some("stmt_alter_table_add_column"),
            ("DropColumn", true) => Some("stmt_alter_table_drop_columns"),
            ("DropColumn", false) => Some("stmt_alter_table_drop_column"),
            ("AlterColumn", _) if changed => Some("stmt_alter_table_change_column"),
            ("AlterColumn", _) => Some("stmt_alter_table_alter_column"),
            (name, _) => ALTER_TABLE_KEYS
                .iter()
                .find(|(action, _)| *action == name)
                .map(|(_, key)| *key),
        };
        keys.extend(key);
    }
    keys
}

/// The keys of `INSERT`: `REPLACE ON`, `REPLACE USING`, `OVERWRITE`, `BY NAME`, `VALUES` with `DEFAULT`, or `INTO`, and a `PARTITION` spec.
fn insert_keys(payload: &Value) -> Vec<&'static str> {
    let present = |name: &str| payload.get(name).is_some_and(|value| !value.is_null());
    let mut keys = vec![match (
        present("replace_on"),
        !items(payload, "replace_using").is_empty(),
    ) {
        (true, _) => "stmt_insert_replace_on",
        (false, true) => "stmt_insert_replace_using",
        (false, false) => insert_key(payload),
    }];
    if !items(payload, "partition").is_empty() {
        keys.push(PARTITION_SPEC_KEY);
    }
    keys
}

/// The key of a plain `INSERT`: `OVERWRITE`, `BY NAME`, `VALUES` with `DEFAULT`, or `INTO`.
fn insert_key(payload: &Value) -> &'static str {
    let set = |name: &str| payload.get(name).and_then(Value::as_bool) == Some(true);
    let defaulted = items(payload, "values")
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .any(|cell| cell.get(DEFAULT_KEYWORD).is_some());
    match (set("overwrite"), set("by_name"), defaulted) {
        (true, _, _) => "stmt_insert_overwrite",
        (false, true, _) => "stmt_insert_by_name",
        (false, false, true) => "stmt_insert_values_default",
        (false, false, false) => "stmt_insert_into",
    }
}

/// The key of a transaction statement or `DROP TEMPORARY VARIABLE`.
fn utility_key(payload: &Value) -> Option<&'static str> {
    let kind = payload.get("kind").and_then(Value::as_str)?;
    UTILITY_KEYS
        .iter()
        .find(|(utility, _)| *utility == kind)
        .map(|(_, key)| *key)
}

/// The keys of `SET`'s items: a session variable set from a query or a value, or a setting that is a form of its own, such as the time zone by either spelling.
fn set_keys(payload: &Value) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    for item in items(payload, "items") {
        let variable = item.get("kind").is_some_and(|kind| !kind.is_null());
        let listed = item.pointer("/name/tuple").is_some();
        let key = match (variable, listed) {
            (true, true) => Some("stmt_set_variable_query"),
            (true, false) => Some("stmt_set_variable"),
            (false, _) => item.get("name").and_then(setting_key),
        };
        keys.extend(key);
    }
    keys
}

/// A list field of a node, none when absent.
fn items<'a>(payload: &'a Value, name: &str) -> &'a [Value] {
    payload
        .get(name)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

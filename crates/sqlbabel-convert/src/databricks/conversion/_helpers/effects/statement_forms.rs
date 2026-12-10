//! Which documented statement form a Databricks effect statement is, by the node kind one statement node covers several forms of.

use serde_json::Value;

use crate::databricks::conversion::constants::{
    ALTER_COLUMN_OPTION, AUTO_CDC_OPTION, AUTO_CDC_SNAPSHOT_SOURCE, CHANGE_KEYWORD,
    DEFAULT_KEYWORD_NODE, REFRESH_POLICY_OPTION,
};
use crate::databricks::conversion::main::_setting_key::setting_key;
use crate::databricks::statement_keys::constants::{
    ADD_COLUMN_KEY, ADD_COLUMNS_KEY, ADD_CONSTRAINT_KEY, ADD_CONSTRAINT_NOVALIDATE_KEY,
    ALTER_COLUMN_KEY, ALTER_MATERIALIZED_VIEW_COLUMN_KEY, ALTER_MATERIALIZED_VIEW_KEY,
    ALTER_STREAMING_TABLE_COLUMN_KEY, ALTER_STREAMING_TABLE_KEY, ALTER_TABLE_KEYS, AUTO_CDC_KEY,
    AUTO_CDC_SNAPSHOT_KEY, BEGIN_ATOMIC_KEY, CHANGE_COLUMN_KEY, COLUMN_CONSTRAINT_KEY,
    COMPOUND_STATEMENT_KEY, COPY_INTO_CREDENTIAL_KEY, CREATE_TABLE_CLONE_KEY, CREATE_TABLE_KEY,
    CREATE_TABLE_LIKE_KEY, DROP_COLUMN_KEY, DROP_COLUMNS_KEY, HIVE_FORMAT_KEY, INSERT_BY_NAME_KEY,
    INSERT_DIRECTORY_HIVE_KEY, INSERT_DIRECTORY_KEY, INSERT_INTO_KEY, INSERT_OVERWRITE_KEY,
    INSERT_REPLACE_ON_KEY, INSERT_REPLACE_USING_KEY, INSERT_VALUES_DEFAULT_KEY,
    MATERIALIZED_VIEW_KEY, MATERIALIZED_VIEW_POLICY_KEY, PARTITION_LOCATION_KEY,
    PARTITION_SPEC_KEY, PROPERTY_ACTION_KEYS, QUERY_TAGS_KEY, QUERY_TAGS_LIST_KEY,
    REPLACE_TABLE_CLONE_KEY, SET_LIST_KEY, SET_VARIABLE_KEY, SET_VARIABLE_QUERY_KEY,
    STREAMING_TABLE_KEY, TABLE_CONSTRAINT_KEY, TABLE_CONSTRAINT_NOVALIDATE_KEY,
    TABLE_PROPERTY_KEYS, UTILITY_KEYS,
};

/// The keys of `CREATE TABLE`: `CLONE`, `LIKE` or the table itself, each key constraint, written `ENABLE NOVALIDATE` or not, a column's own constraint, a Hive storage format, and each property that is a form of its own.
pub(crate) fn create_table_keys(payload: &Value) -> Vec<&'static str> {
    let constraints: &[Value] = items(payload, "constraints");
    let cloned = payload
        .get("clone_source")
        .is_some_and(|source| !source.is_null());
    let replaced = payload.get("or_replace").and_then(Value::as_bool) == Some(true);
    let liked = constraints
        .iter()
        .any(|constraint| constraint.get("Like").is_some());
    let mut keys: Vec<&'static str> = vec![match (cloned, replaced, liked) {
        (true, true, _) => REPLACE_TABLE_CLONE_KEY,
        (true, false, _) => CREATE_TABLE_CLONE_KEY,
        (false, _, true) => CREATE_TABLE_LIKE_KEY,
        (false, _, false) => CREATE_TABLE_KEY,
    }];
    for constraint in constraints {
        if constraint.get("PrimaryKey").is_some() || constraint.get("ForeignKey").is_some() {
            let key = constraint_key(
                constraint,
                (TABLE_CONSTRAINT_KEY, TABLE_CONSTRAINT_NOVALIDATE_KEY),
            );
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    if items(payload, "columns")
        .iter()
        .any(|column| !items(column, "constraint_order").is_empty())
    {
        keys.push(COLUMN_CONSTRAINT_KEY);
    }
    for property in items(payload, "properties") {
        if property.pointer("/file_format_property/hive_format/boolean/value")
            == Some(&Value::Bool(true))
        {
            keys.push(HIVE_FORMAT_KEY);
        }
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
pub(crate) fn alter_table_keys(payload: &Value) -> Vec<&'static str> {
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
            ("AddColumn", true) => Some(ADD_COLUMNS_KEY),
            ("AddColumn", false) => Some(ADD_COLUMN_KEY),
            ("DropColumn", true) => Some(DROP_COLUMNS_KEY),
            ("DropColumn", false) => Some(DROP_COLUMN_KEY),
            ("AlterColumn", _) if changed => Some(CHANGE_COLUMN_KEY),
            ("AlterColumn", _) => Some(ALTER_COLUMN_KEY),
            ("AddConstraint", _) => Some(constraint_key(
                body,
                (ADD_CONSTRAINT_KEY, ADD_CONSTRAINT_NOVALIDATE_KEY),
            )),
            ("SetLocation", _) if !items(payload, "partition").is_empty() => {
                Some(PARTITION_LOCATION_KEY)
            }
            ("SetProperty", _) => items(body, "properties")
                .iter()
                .filter_map(|property| property.get(0).and_then(Value::as_str))
                .find_map(property_action_key),
            (name, _) => ALTER_TABLE_KEYS
                .iter()
                .find(|(action, _)| *action == name)
                .map(|(_, key)| *key),
        };
        keys.extend(key);
    }
    keys
}

/// The key of an action an `ALTER TABLE` writes as a property, by the property's words.
fn property_action_key(words: &str) -> Option<&'static str> {
    PROPERTY_ACTION_KEYS
        .iter()
        .find(|(property, _)| *property == words)
        .map(|(_, key)| *key)
}

/// The keys of `INSERT`: `REPLACE ON`, `REPLACE USING`, `OVERWRITE`, `BY NAME`, `VALUES` with `DEFAULT`, or `INTO`, and a `PARTITION` spec.
pub(crate) fn insert_keys(payload: &Value) -> Vec<&'static str> {
    let present = |name: &str| payload.get(name).is_some_and(|value| !value.is_null());
    let mut keys = vec![match (
        present("replace_on"),
        !items(payload, "replace_using").is_empty(),
    ) {
        (true, _) => INSERT_REPLACE_ON_KEY,
        (false, true) => INSERT_REPLACE_USING_KEY,
        (false, false) => insert_key(payload),
    }];
    if !items(payload, "partition").is_empty() {
        keys.push(PARTITION_SPEC_KEY);
    }
    keys
}

/// The key of a plain `INSERT`: `OVERWRITE DIRECTORY` with `USING` or in the Hive format, `OVERWRITE`, `BY NAME`, `VALUES` with `DEFAULT`, or `INTO`.
pub(crate) fn insert_key(payload: &Value) -> &'static str {
    if let Some(directory) = payload.get("directory").filter(|value| !value.is_null()) {
        return match directory.get("using").is_some_and(|using| !using.is_null()) {
            true => INSERT_DIRECTORY_KEY,
            false => INSERT_DIRECTORY_HIVE_KEY,
        };
    }
    let set = |name: &str| payload.get(name).and_then(Value::as_bool) == Some(true);
    let defaulted = items(payload, "values")
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .any(|cell| cell.get(DEFAULT_KEYWORD_NODE).is_some());
    match (set("overwrite"), set("by_name"), defaulted) {
        (true, _, _) => INSERT_OVERWRITE_KEY,
        (false, true, _) => INSERT_BY_NAME_KEY,
        (false, false, true) => INSERT_VALUES_DEFAULT_KEY,
        (false, false, false) => INSERT_INTO_KEY,
    }
}

/// The key of a statement the parser keeps by its keywords, such as a transaction statement or `DROP TEMPORARY VARIABLE`; a materialized view created with a `REFRESH POLICY`, or altered by a column action, is a form apart.
pub(crate) fn utility_key(payload: &Value) -> Option<&'static str> {
    let kind = payload.get("kind").and_then(Value::as_str)?;
    let key = UTILITY_KEYS
        .iter()
        .find(|(utility, _)| *utility == kind)
        .map(|(_, key)| *key)?;
    let option = |spelled: fn(&str) -> bool| {
        items(payload, "operands").iter().any(|operand| {
            operand
                .pointer("/property/this/var/this")
                .and_then(Value::as_str)
                .is_some_and(spelled)
        })
    };
    Some(match key {
        MATERIALIZED_VIEW_KEY if option(|words| words.starts_with(REFRESH_POLICY_OPTION)) => {
            MATERIALIZED_VIEW_POLICY_KEY
        }
        ALTER_MATERIALIZED_VIEW_KEY if option(|words| words.starts_with(ALTER_COLUMN_OPTION)) => {
            ALTER_MATERIALIZED_VIEW_COLUMN_KEY
        }
        ALTER_STREAMING_TABLE_KEY if option(|words| words.starts_with(ALTER_COLUMN_OPTION)) => {
            ALTER_STREAMING_TABLE_COLUMN_KEY
        }
        STREAMING_TABLE_KEY
            if option(|words| {
                words.starts_with(AUTO_CDC_OPTION) && words.contains(AUTO_CDC_SNAPSHOT_SOURCE)
            }) =>
        {
            AUTO_CDC_SNAPSHOT_KEY
        }
        STREAMING_TABLE_KEY if option(|words| words.starts_with(AUTO_CDC_OPTION)) => AUTO_CDC_KEY,
        key => key,
    })
}

/// The key of `COPY INTO` written `WITH (CREDENTIAL ...)` on its target; none for a plain `COPY INTO`, which its node links alone.
pub(crate) fn copy_key(payload: &Value) -> Option<&'static str> {
    payload
        .get("target_credentials")
        .is_some_and(|credentials| !credentials.is_null())
        .then_some(COPY_INTO_CREDENTIAL_KEY)
}

/// The key `keys` gives the node's `field`, an absent or null field read as none written.
pub(crate) fn keyed(
    payload: &Value,
    field: &str,
    keys: &[(Option<&str>, &'static str)],
) -> Option<&'static str> {
    let written: Option<&str> = payload.get(field).and_then(Value::as_str);
    keys.iter()
        .find(|(spelled, _)| *spelled == written)
        .map(|(_, key)| *key)
}

/// The key of a `BEGIN ... END` block: `BEGIN ATOMIC` is a form apart from the compound statement.
pub(crate) fn scripting_key(payload: &Value) -> &'static str {
    if payload.get("atomic").and_then(Value::as_bool) == Some(true) {
        BEGIN_ATOMIC_KEY
    } else {
        COMPOUND_STATEMENT_KEY
    }
}

/// The keys of `SET`'s items: a session variable set from a query or a value, or a setting that is a form of its own, such as the time zone by either spelling; a bare `SET` lists the settings, and `SET QUERY_TAGS` without a value lists the tags.
pub(crate) fn set_keys(payload: &Value) -> Vec<&'static str> {
    let set_items = items(payload, "items");
    if set_items.is_empty() {
        return vec![SET_LIST_KEY];
    }
    let mut keys: Vec<&'static str> = Vec::new();
    for item in set_items {
        let variable = item.get("kind").is_some_and(|kind| !kind.is_null());
        let listed = item.pointer("/name/tuple").is_some();
        let listing = item.pointer("/name/identifier").is_some()
            && item
                .get("value")
                .is_none_or(|value| value.get("null").is_some());
        let key = match (variable, listed) {
            (true, true) => Some(SET_VARIABLE_QUERY_KEY),
            (true, false) => Some(SET_VARIABLE_KEY),
            (false, _) => match item.get("name").and_then(setting_key) {
                Some(QUERY_TAGS_KEY) if listing => Some(QUERY_TAGS_LIST_KEY),
                key => key,
            },
        };
        keys.extend(key);
    }
    keys
}

/// The key a refusal of the constraint `constraint` names: `novalidate` when it is written `ENABLE NOVALIDATE`, otherwise `plain`.
pub(crate) fn constraint_key(
    constraint: &Value,
    (plain, novalidate): (&'static str, &'static str),
) -> &'static str {
    let modifiers = constraint
        .as_object()
        .and_then(|constraint| constraint.values().next())
        .and_then(|body| body.get("modifiers"));
    let flagged = |name: &str| {
        modifiers
            .and_then(|modifiers| modifiers.get(name))
            .and_then(Value::as_bool)
    };
    match (flagged("enabled"), flagged("validated")) {
        (Some(true), Some(false)) => novalidate,
        _ => plain,
    }
}

/// A list field of a node, none when absent.
pub(crate) fn items<'a>(payload: &'a Value, name: &str) -> &'a [Value] {
    payload
        .get(name)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

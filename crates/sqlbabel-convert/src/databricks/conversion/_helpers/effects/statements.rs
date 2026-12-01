//! One statement of an effect case as DuckDB SQL, by its kind.

use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::databricks::conversion::_helpers::effects::alter::alter_table;
use crate::databricks::conversion::_helpers::effects::catalog::Catalog;
use crate::databricks::conversion::_helpers::effects::objects::{
    alter_view, comment, create_table, create_view, drop_table, drop_view,
};
use crate::databricks::conversion::_helpers::effects::rows::{
    delete, insert, merge, truncate, update,
};
use crate::databricks::conversion::_helpers::effects::session::{declare, set, utility};
use crate::databricks::conversion::_helpers::support::tree::{node_kind, refused};
use crate::databricks::conversion::constants::{
    DATE_FUNCTION_RULE, MAX_TREE_DEPTH, SCRIPT_ZONE_DETAIL, SCRIPT_ZONE_REASON,
    TIMESTAMP_TYPE_NODE, UTC_ZONE_NAMES,
};
use crate::databricks::conversion::models::DatabricksType;

/// `tree` as DuckDB SQL, the catalog updated with what it defines.
pub(crate) fn effect_statement(
    tree: &Expression,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if tree.tree_depth() > MAX_TREE_DEPTH {
        return Err(refused(
            "statement",
            format!("the statement nests beyond the {MAX_TREE_DEPTH} levels conversion accepts"),
        ));
    }
    let node = serde_json::to_value(tree)
        .map_err(|error| refused("statement", format!("the tree does not serialise: {error}")))?;
    let Some((kind, payload)) = node_kind(&node) else {
        return Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        ));
    };
    let convert: Convert = match kind {
        "create_table" => create_table,
        "create_view" => create_view,
        "alter_table" => alter_table,
        "alter_view" => alter_view,
        "drop_table" => drop_table,
        "drop_view" => drop_view,
        "comment" => comment,
        "insert" => insert,
        "update" => update,
        "delete" => delete,
        "merge" => merge,
        "truncate" => truncate,
        "declare" => declare,
        "set_statement" => set,
        "utility_statement" => utility,
        kind => {
            return Err(refused(
                kind,
                format!("no rule converts a {kind} statement"),
            ));
        }
    };
    if let Some(zone) = catalog
        .zone
        .as_deref()
        .filter(|zone| !UTC_ZONE_NAMES.contains(zone))
        && reads_times(payload, convert, catalog)
    {
        return Err(refused(
            kind,
            format!("{SCRIPT_ZONE_REASON} `{zone}`, {SCRIPT_ZONE_DETAIL}"),
        ));
    }
    convert(payload, (catalog, log))
}

/// The conversion of one statement kind.
type Convert = fn(&Value, (&mut Catalog, &ProvenanceLog)) -> Result<String, Refusal>;

/// Whether the statement `payload` reads or writes times, which Databricks reads in the session's zone: a TIMESTAMP type or literal, a column, table or variable the case typed TIMESTAMP, a table whose columns have defaults, which Databricks evaluates when a row is written, a `DEFAULT` that sets a value from its declared default, which Databricks evaluates again, or a date or time function its conversion applies, found by converting it against a copy of the catalog.
fn reads_times(payload: &Value, convert: Convert, catalog: &Catalog) -> bool {
    let zoned = |data_type: DatabricksType| {
        data_type
            .name()
            .replace("TIMESTAMP_NTZ", "")
            .contains("TIMESTAMP")
    };
    let mut timed: Vec<&str> = Vec::new();
    for relation in &catalog.relations {
        let columns: Vec<&str> = relation
            .columns
            .iter()
            .filter(|column| zoned(column.data_type))
            .map(|column| column.name.as_str())
            .collect();
        if !columns.is_empty()
            || relation
                .columns
                .iter()
                .any(|column| column.default.is_some())
        {
            timed.push(&relation.name);
            timed.extend(columns);
        }
    }
    timed.extend(
        catalog
            .variables
            .iter()
            .filter(|variable| zoned(variable.data_type))
            .map(|variable| variable.name.as_str()),
    );
    let log = ProvenanceLog::default();
    let functions = match convert(payload, (&mut catalog.clone(), &log)) {
        Ok(_) => log.finish().rules.contains(DATE_FUNCTION_RULE),
        Err(_) => false,
    };
    functions || holds_timestamp(payload, &timed)
}

/// Whether `name` is among `timed`, compared without case.
fn names_timed(name: &str, timed: &[&str]) -> bool {
    timed.iter().any(|known| known.eq_ignore_ascii_case(name))
}

/// Whether `node` holds a TIMESTAMP type, literal or function-style cast, a `DEFAULT` value, or a name among `timed`.
fn holds_timestamp(node: &Value, timed: &[&str]) -> bool {
    match node {
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| match (key.as_str(), value) {
                ("data_type", Value::String(name)) => name == TIMESTAMP_TYPE_NODE,
                ("literal_type", Value::String(kind)) => kind.starts_with("timestamp"),
                ("var", Value::Object(var)) if var.get("this") == Some(&json!("DEFAULT")) => true,
                ("name", Value::String(name)) => {
                    names_timed(name, timed) || name.eq_ignore_ascii_case(TIMESTAMP_TYPE_NODE)
                }
                _ => holds_timestamp(value, timed),
            }),
        Value::Array(items) => items.iter().any(|item| holds_timestamp(item, timed)),
        _ => false,
    }
}

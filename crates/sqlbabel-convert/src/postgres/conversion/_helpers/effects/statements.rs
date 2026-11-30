//! One statement of an effect case as DuckDB SQL, by its kind.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::postgres::conversion::_helpers::effects::catalog::Catalog;
use crate::postgres::conversion::_helpers::effects::objects::{
    alter, comment, create_object, create_table, create_view, drop_object,
};
use crate::postgres::conversion::_helpers::effects::rows::{
    delete, execute, insert, merge, prepare, select_into, truncate, update,
};
use crate::postgres::conversion::_helpers::effects::session::utility;
use crate::postgres::conversion::_helpers::support::tree::{node_kind, refused};
use crate::postgres::conversion::constants::MAX_TREE_DEPTH;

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
    converted(&node, (catalog, log))
}

/// One statement node as DuckDB SQL; a prepared statement's own statement converts the same way.
fn converted(
    node: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let Some((kind, payload)) = node_kind(node) else {
        return Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        ));
    };
    match kind {
        "create_table" => create_table(payload, (catalog, log)),
        "create_view" => create_view(payload, (catalog, log)),
        "create_object" => create_object(payload, (catalog, log)),
        "alter_object" => alter(payload, (catalog, log)),
        "drop_object" => drop_object(payload, (catalog, log)),
        "comment" => comment(payload, (catalog, log)),
        "insert" => insert(payload, (catalog, log)),
        "update" => update(payload, (catalog, log)),
        "delete" => delete(payload, (catalog, log)),
        "truncate" => truncate(payload, (catalog, log)),
        "merge" => merge(payload, (catalog, log)),
        "select" if !payload.get("into").is_none_or(Value::is_null) => {
            select_into(payload, (catalog, log))
        }
        "prepare" => prepare(payload, (catalog, log), converted),
        "execute" => execute(payload, (catalog, log)),
        "utility_statement" => utility(payload, (catalog, log)),
        kind => Err(refused(
            kind,
            format!("no rule converts a {kind} statement"),
        )),
    }
}
